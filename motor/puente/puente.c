/* The bridge between SharkStream and its engine (libobs).
 *
 * The application is written in Rust; this file is the only place that includes
 * the headers of the engine. It turns what the application needs into a few
 * plain functions (numbers, text and pointers), so the structures of libobs are
 * always filled in by the C compiler from the real headers of the pinned version.
 */

#include <obs.h>
#include <graphics/vec2.h>
#include <util/base.h>
#include <util/bmem.h>
#include <util/platform.h>
#include <util/threading.h>

#include <math.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>

/* Results of ss_engine_start. */
#define SS_OK 0
#define SS_STARTUP_FAILED 1
#define SS_AUDIO_FAILED 2
#define SS_VIDEO_FAILED 3
#define SS_MODULES_FAILED 4

/* Results of ss_show_screen. */
#define SS_SCREEN_NO_SOURCE 1
#define SS_SCREEN_NO_MONITOR 2

/* The modules that are built for SharkStream (motor/compilar.ps1). They are
 * loaded one by one: the loader of libobs for its own modules stops at the first
 * one of OBS's full list that is missing. */
static const char *const modules[] = {
	"win-capture", "win-wasapi",  "win-dshow", "image-source", "obs-text",    "obs-filters",   "obs-transitions",
	"obs-ffmpeg",  "obs-nvenc",   "obs-qsv11", "obs-x264",     "obs-outputs", "rtmp-services",
};

typedef void (*ss_log_fn)(int level, const char *text, void *param);

static ss_log_fn log_fn;
static void *log_param;

static obs_scene_t *scene;
static obs_source_t *screen;

/* Results of ss_recording_start. */
#define SS_RECORDING_NO_ENCODER 1
#define SS_RECORDING_NO_OUTPUT 2
#define SS_RECORDING_NOT_STARTED 3

/* The sound: what the computer plays and the microphone, each with its meter.
 * They go to the output channels 1 and 2 (0 is the picture), so every
 * recording and stream hears both. */
#define SS_AUDIO_DESKTOP 0
#define SS_AUDIO_MICROPHONE 1
#define SS_AUDIO_COUNT 2

struct audio {
	obs_source_t *source;
	obs_volmeter_t *meter;
	/* The loudest peak of the last update, in dB: the bits of a float, since
	 * the meter writes it from the audio thread. */
	volatile long peak;
};

static struct audio audio[SS_AUDIO_COUNT];

/* The recording: its encoders and output are made on the first recording and
 * kept for the next ones. */
static const char *video_encoder_id;
static obs_encoder_t *recording_video;
static obs_encoder_t *recording_audio;
static obs_output_t *recording;
/* The code of the last stop of the recording (OBS_OUTPUT_…). */
static volatile long recording_stop_code;

static void on_log(int level, const char *format, va_list args, void *param)
{
	char text[4096];

	(void)param;
	vsnprintf(text, sizeof(text), format, args);
	if (log_fn)
		log_fn(level, text, log_param);
}

/* Everything libobs logs goes to `fn`, already formatted. It may be called from
 * any thread. */
void ss_set_log(ss_log_fn fn, void *param)
{
	log_fn = fn;
	log_param = param;
	base_set_log_handler(on_log, NULL);
}

static bool has_input_type(const char *wanted)
{
	const char *id;

	for (size_t i = 0; obs_enum_input_types(i, &id); i++) {
		if (strcmp(id, wanted) == 0)
			return true;
	}
	return false;
}

static int load_modules(const char *base_dir)
{
	int loaded = 0;

	for (size_t i = 0; i < sizeof(modules) / sizeof(modules[0]); i++) {
		char binary[1024];
		char data[1024];
		obs_module_t *module = NULL;

		snprintf(binary, sizeof(binary), "%s/core/%s/%s.dll", base_dir, modules[i], modules[i]);
		snprintf(data, sizeof(data), "%s/core/%s/data", base_dir, modules[i]);

		int result = obs_open_module(&module, binary, data);
		if (result != MODULE_SUCCESS) {
			blog(LOG_WARNING, "[sharkstream] module '%s' could not be opened (%d): %s", modules[i], result,
			     binary);
			continue;
		}
		if (!obs_init_module(module)) {
			blog(LOG_WARNING, "[sharkstream] module '%s' did not start", modules[i]);
			continue;
		}
		loaded++;
	}

	obs_post_load_modules();
	obs_log_loaded_modules();
	return loaded;
}

/* Starts the engine. `base_dir` is the folder that holds `bin`, `core` and
 * `data` (with forward slashes); the working directory must be `bin/64bit`,
 * because libobs looks for its own data relative to it. With SS_VIDEO_FAILED,
 * `detail` receives the code of obs_reset_video. */
int ss_engine_start(const char *locale, const char *config_dir, const char *base_dir, uint32_t width, uint32_t height,
		    uint32_t fps, int *detail)
{
	if (detail)
		*detail = 0;

	if (!obs_startup(locale, config_dir, NULL))
		return SS_STARTUP_FAILED;

	struct obs_audio_info audio = {0};
	audio.samples_per_sec = 48000;
	audio.speakers = SPEAKERS_STEREO;
	if (!obs_reset_audio(&audio))
		return SS_AUDIO_FAILED;

	struct obs_video_info video = {0};
	video.graphics_module = "libobs-d3d11";
	video.fps_num = fps;
	video.fps_den = 1;
	video.base_width = width;
	video.base_height = height;
	video.output_width = width;
	video.output_height = height;
	video.output_format = VIDEO_FORMAT_NV12;
	video.adapter = 0;
	video.gpu_conversion = true;
	video.colorspace = VIDEO_CS_709;
	video.range = VIDEO_RANGE_PARTIAL;
	video.scale_type = OBS_SCALE_BICUBIC;

	int result = obs_reset_video(&video);
	if (result != OBS_VIDEO_SUCCESS) {
		if (detail)
			*detail = result;
		return SS_VIDEO_FAILED;
	}

	int loaded = load_modules(base_dir);
	blog(LOG_INFO, "[sharkstream] %d modules loaded", loaded);
	if (!has_input_type("monitor_capture"))
		return SS_MODULES_FAILED;

	return SS_OK;
}

const char *ss_engine_version(void)
{
	return obs_get_version_string();
}

/* ---- Choices: devices and monitors ---- */

/* What the lists of ss_list are about. */
#define SS_LIST_DESKTOP 0
#define SS_LIST_MICROPHONE 1
#define SS_LIST_MONITORS 2

typedef void (*ss_item_fn)(void *param, const char *name, const char *id);

/* Calls `fn` with each option the source offers for its setting `setting`
 * (the enabled ones), in the order of the engine. */
static void list_options(obs_source_t *source, const char *setting, ss_item_fn fn, void *param)
{
	if (!source)
		return;
	obs_properties_t *properties = obs_source_properties(source);
	obs_property_t *list = properties ? obs_properties_get(properties, setting) : NULL;
	if (list) {
		size_t count = obs_property_list_item_count(list);
		for (size_t i = 0; i < count; i++) {
			const char *id = obs_property_list_item_string(list, i);
			const char *name = obs_property_list_item_name(list, i);
			if (id && !obs_property_list_item_disabled(list, i))
				fn(param, name ? name : id, id);
		}
	}
	if (properties)
		obs_properties_destroy(properties);
}

static obs_source_t *audio_source(int which);

/* The sound devices (SS_LIST_DESKTOP, SS_LIST_MICROPHONE) or the monitors
 * (SS_LIST_MONITORS) there are now. */
void ss_list(int kind, ss_item_fn fn, void *param)
{
	if (kind == SS_LIST_MONITORS)
		list_options(screen, "monitor_id", fn, param);
	else
		list_options(audio_source(kind), "device_id", fn, param);
}

/* ---- The screen ---- */

struct monitor_choice {
	const char *wanted;
	char first[512];
	bool found;
};

static void choose_monitor(void *param, const char *name, const char *id)
{
	struct monitor_choice *choice = param;

	(void)name;
	if (!choice->first[0])
		snprintf(choice->first, sizeof(choice->first), "%s", id);
	if (choice->wanted && strcmp(choice->wanted, id) == 0)
		choice->found = true;
}

/* Shows the monitor `monitor_id` (or the first one if it is empty or no longer
 * there). */
static int set_monitor(const char *monitor_id)
{
	struct monitor_choice choice = {0};
	choice.wanted = monitor_id && monitor_id[0] ? monitor_id : NULL;
	list_options(screen, "monitor_id", choose_monitor, &choice);
	if (!choice.first[0])
		return SS_SCREEN_NO_MONITOR;

	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "monitor_id", choice.found ? choice.wanted : choice.first);
	obs_source_update(screen, settings);
	obs_data_release(settings);
	return SS_OK;
}

/* Puts a monitor of the system on the canvas, scaled to fit: `monitor_id`, or
 * the first one. Once it is there, changes the monitor. */
int ss_show_screen(const char *monitor_id)
{
	if (scene)
		return set_monitor(monitor_id);

	screen = obs_source_create("monitor_capture", "Pantalla", NULL, NULL);
	if (!screen)
		return SS_SCREEN_NO_SOURCE;

	if (set_monitor(monitor_id) != SS_OK) {
		obs_source_release(screen);
		screen = NULL;
		return SS_SCREEN_NO_MONITOR;
	}

	struct obs_video_info video;
	struct vec2 bounds;
	obs_get_video_info(&video);
	vec2_set(&bounds, (float)video.base_width, (float)video.base_height);

	scene = obs_scene_create("Escena");
	obs_sceneitem_t *item = obs_scene_add(scene, screen);
	obs_sceneitem_set_bounds_type(item, OBS_BOUNDS_SCALE_INNER);
	obs_sceneitem_set_bounds(item, &bounds);

	obs_set_output_source(0, obs_scene_get_source(scene));
	return SS_OK;
}

/* ---- Sound ---- */

static void store_peak(volatile long *slot, float value)
{
	long bits;

	memcpy(&bits, &value, sizeof(bits));
	os_atomic_set_long(slot, bits);
}

static float load_peak(const volatile long *slot)
{
	long bits = os_atomic_load_long(slot);
	float value;

	memcpy(&value, &bits, sizeof(value));
	return value;
}

static void on_levels(void *param, const float magnitude[MAX_AUDIO_CHANNELS], const float peak[MAX_AUDIO_CHANNELS],
		      const float input_peak[MAX_AUDIO_CHANNELS])
{
	struct audio *entry = param;
	float loudest = -INFINITY;

	(void)magnitude;
	(void)input_peak;
	/* The mix is stereo: two channels. */
	for (int i = 0; i < 2; i++) {
		if (peak[i] > loudest)
			loudest = peak[i];
	}
	store_peak(&entry->peak, loudest);
}

/* The device `device_id`; "default" (or empty) is the one chosen in Windows,
 * following it if it changes. */
static const char *device_or_default(const char *device_id)
{
	return device_id && device_id[0] ? device_id : "default";
}

static bool add_audio(int which, const char *type, const char *name, uint32_t channel, const char *device_id)
{
	struct audio *entry = &audio[which];

	store_peak(&entry->peak, -INFINITY);

	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "device_id", device_or_default(device_id));
	entry->source = obs_source_create(type, name, settings, NULL);
	obs_data_release(settings);
	if (!entry->source)
		return false;

	entry->meter = obs_volmeter_create(OBS_FADER_LOG);
	obs_volmeter_attach_source(entry->meter, entry->source);
	obs_volmeter_add_callback(entry->meter, on_levels, entry);

	obs_set_output_source(channel, entry->source);
	return true;
}

/* Starts the sound of the computer and the microphone, from the devices given
 * (empty: the ones of Windows). Returns a bit for each one that could be created
 * (1 the computer, 2 the microphone). */
int ss_audio_start(const char *desktop_id, const char *microphone_id)
{
	int created = 0;

	if (audio[SS_AUDIO_DESKTOP].source ||
	    add_audio(SS_AUDIO_DESKTOP, "wasapi_output_capture", "Sonido del equipo", 1, desktop_id))
		created |= 1;
	if (audio[SS_AUDIO_MICROPHONE].source ||
	    add_audio(SS_AUDIO_MICROPHONE, "wasapi_input_capture", "Micrófono", 2, microphone_id))
		created |= 2;
	return created;
}

/* Changes the device of a sound. */
void ss_audio_set_device(int which, const char *device_id)
{
	obs_source_t *source = audio_source(which);
	if (!source)
		return;
	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "device_id", device_or_default(device_id));
	obs_source_update(source, settings);
	obs_data_release(settings);
}

static obs_source_t *audio_source(int which)
{
	return which >= 0 && which < SS_AUDIO_COUNT ? audio[which].source : NULL;
}

void ss_audio_set_muted(int which, bool muted)
{
	obs_source_t *source = audio_source(which);
	if (source)
		obs_source_set_muted(source, muted);
}

bool ss_audio_muted(int which)
{
	obs_source_t *source = audio_source(which);
	return source ? obs_source_muted(source) : false;
}

/* The loudest peak of the last moment, in dB (-inf in silence, 0 at most). */
float ss_audio_peak(int which)
{
	return audio_source(which) ? load_peak(&audio[which].peak) : -INFINITY;
}

static void stop_audio(void)
{
	for (int i = 0; i < SS_AUDIO_COUNT; i++) {
		struct audio *entry = &audio[i];

		if (entry->meter) {
			obs_volmeter_remove_callback(entry->meter, on_levels, entry);
			obs_volmeter_detach_source(entry->meter);
			obs_volmeter_destroy(entry->meter);
			entry->meter = NULL;
		}
		if (entry->source) {
			obs_set_output_source(1 + i, NULL);
			obs_source_release(entry->source);
			entry->source = NULL;
		}
	}
}

/* ---- Encoders ---- */

/* The video encoders, best first: those of the graphics card (NVIDIA, AMD,
 * Intel) and, without one, the processor. The engine only registers the ones of
 * a card that is present and works. */
static const char *const video_encoders[] = {
	"obs_nvenc_h264_tex",
	"h264_texture_amf",
	"obs_qsv11_v2",
	"obs_x264",
};

static bool has_encoder_type(const char *wanted)
{
	const char *id;

	for (size_t i = 0; obs_enum_encoder_types(i, &id); i++) {
		if (strcmp(id, wanted) == 0)
			return true;
	}
	return false;
}

/* The id of the video encoder SharkStream uses, or NULL if there is none. */
const char *ss_video_encoder(void)
{
	if (video_encoder_id)
		return video_encoder_id;
	for (size_t i = 0; i < sizeof(video_encoders) / sizeof(video_encoders[0]); i++) {
		if (has_encoder_type(video_encoders[i])) {
			video_encoder_id = video_encoders[i];
			break;
		}
	}
	return video_encoder_id;
}

/* High quality for a recording that will be edited: constant quality and a
 * keyframe every two seconds, so the editor can jump around the video. */
static obs_data_t *recording_video_settings(const char *id)
{
	obs_data_t *settings = obs_data_create();

	obs_data_set_int(settings, "keyint_sec", 2);
	obs_data_set_string(settings, "profile", "high");
	if (strcmp(id, "obs_x264") == 0) {
		obs_data_set_string(settings, "rate_control", "CRF");
		obs_data_set_int(settings, "crf", 20);
		obs_data_set_string(settings, "preset", "veryfast");
	} else if (strcmp(id, "h264_texture_amf") == 0) {
		obs_data_set_string(settings, "rate_control", "CQP");
		obs_data_set_int(settings, "cqp", 20);
		obs_data_set_string(settings, "preset", "quality");
	} else {
		/* NVENC and QuickSync. */
		obs_data_set_string(settings, "rate_control", "CQP");
		obs_data_set_int(settings, "cqp", 20);
	}
	return settings;
}

/* ---- Recording ---- */

static void on_recording_stop(void *param, calldata_t *data)
{
	(void)param;
	os_atomic_set_long(&recording_stop_code, (long)calldata_int(data, "code"));
}

static bool prepare_recording(void)
{
	if (recording)
		return true;

	const char *id = ss_video_encoder();
	if (!id)
		return false;

	obs_data_t *settings = recording_video_settings(id);
	recording_video = obs_video_encoder_create(id, "Grabación (video)", settings, NULL);
	obs_data_release(settings);

	settings = obs_data_create();
	obs_data_set_int(settings, "bitrate", 192);
	/* Mix 0: everything that sounds. */
	recording_audio = obs_audio_encoder_create("ffmpeg_aac", "Grabación (audio)", settings, 0, NULL);
	obs_data_release(settings);

	/* The file is written by a process of its own (obs-ffmpeg-mux), and the
	 * recording only counts as stopped once that process has closed it. */
	recording = obs_output_create("ffmpeg_muxer", "Grabación", NULL, NULL);
	if (!recording_video || !recording_audio || !recording)
		return false;

	obs_encoder_set_video(recording_video, obs_get_video());
	obs_encoder_set_audio(recording_audio, obs_get_audio());
	obs_output_set_video_encoder(recording, recording_video);
	obs_output_set_audio_encoder(recording, recording_audio, 0);
	signal_handler_connect(obs_output_get_signal_handler(recording), "stop", on_recording_stop, NULL);
	return true;
}

static void release_recording(void)
{
	if (recording) {
		if (obs_output_active(recording)) {
			/* Closing in the middle of a recording: it is finished properly,
			 * waiting a little for the file to be written. */
			obs_output_stop(recording);
			for (int i = 0; i < 1000 && obs_output_active(recording); i++)
				os_sleep_ms(10);
			if (obs_output_active(recording))
				obs_output_force_stop(recording);
		}
		signal_handler_disconnect(obs_output_get_signal_handler(recording), "stop", on_recording_stop, NULL);
		obs_output_release(recording);
		recording = NULL;
	}
	if (recording_video) {
		obs_encoder_release(recording_video);
		recording_video = NULL;
	}
	if (recording_audio) {
		obs_encoder_release(recording_audio);
		recording_audio = NULL;
	}
	video_encoder_id = NULL;
}

/* Starts recording into the folder `folder` (forward slashes, already created).
 * The path of the new file is written to `path`. */
int ss_recording_start(const char *folder, char *path, size_t path_size)
{
	if (path && path_size)
		path[0] = '\0';
	if (!ss_video_encoder())
		return SS_RECORDING_NO_ENCODER;
	if (!prepare_recording())
		return SS_RECORDING_NO_OUTPUT;
	if (obs_output_active(recording))
		return SS_OK;

	char *name = os_generate_formatted_filename("mp4", true, "SharkStream %CCYY-%MM-%DD %hh-%mm-%ss");
	char file[1024];
	snprintf(file, sizeof(file), "%s/%s", folder, name);
	bfree(name);
	if (path && path_size)
		snprintf(path, path_size, "%s", file);

	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "path", file);
	/* Fragmented MP4: it stays readable even if the computer goes down in the
	 * middle of a recording. */
	obs_data_set_string(settings, "muxer_settings", "movflags=frag_keyframe+empty_moov+delay_moov");
	obs_output_update(recording, settings);
	obs_data_release(settings);

	os_atomic_set_long(&recording_stop_code, OBS_OUTPUT_SUCCESS);
	if (!obs_output_start(recording))
		return SS_RECORDING_NOT_STARTED;
	return SS_OK;
}

/* Asks the recording to end. It goes on until the file is closed: see
 * ss_recording_active. */
void ss_recording_stop(void)
{
	if (recording)
		obs_output_stop(recording);
}

/* Whether the recording is running (or still closing its file). */
bool ss_recording_active(void)
{
	return recording ? obs_output_active(recording) : false;
}

/* How the last recording ended (OBS_OUTPUT_SUCCESS, or the code of the
 * error) and, if the engine gave one, the reason, in English. */
int ss_recording_result(const char **error)
{
	if (error)
		*error = recording ? obs_output_get_last_error(recording) : NULL;
	return (int)os_atomic_load_long(&recording_stop_code);
}

/* ---- Live stream ---- */

/* States of ss_stream_state. */
#define SS_STREAM_OFF 0
#define SS_STREAM_CONNECTING 1
#define SS_STREAM_LIVE 2
#define SS_STREAM_RECONNECTING 3

/* Results of ss_stream_start. */
#define SS_STREAM_NO_ENCODER 1
#define SS_STREAM_NO_OUTPUT 2
#define SS_STREAM_NOT_STARTED 3

static obs_encoder_t *stream_video;
static obs_encoder_t *stream_audio;
static obs_service_t *stream_service;
static obs_output_t *stream;
/* Between the start and the connection (or its failure). */
static volatile bool stream_connecting;
static volatile long stream_stop_code;

/* Constant bitrate, as the platforms ask, with a keyframe every two seconds. */
static obs_data_t *stream_video_settings(const char *id, int bitrate)
{
	obs_data_t *settings = obs_data_create();

	obs_data_set_string(settings, "rate_control", "CBR");
	obs_data_set_int(settings, "bitrate", bitrate);
	obs_data_set_int(settings, "keyint_sec", 2);
	obs_data_set_string(settings, "profile", "high");
	if (strcmp(id, "obs_x264") == 0)
		obs_data_set_string(settings, "preset", "veryfast");
	else if (strcmp(id, "h264_texture_amf") == 0)
		obs_data_set_string(settings, "preset", "quality");
	return settings;
}

static void on_stream_start(void *param, calldata_t *data)
{
	(void)param;
	(void)data;
	os_atomic_set_bool(&stream_connecting, false);
}

static void on_stream_stop(void *param, calldata_t *data)
{
	(void)param;
	os_atomic_set_long(&stream_stop_code, (long)calldata_int(data, "code"));
	os_atomic_set_bool(&stream_connecting, false);
}

static bool prepare_stream(int bitrate)
{
	const char *id = ss_video_encoder();
	if (!id)
		return false;

	obs_data_t *settings = stream_video_settings(id, bitrate);
	if (stream_video)
		obs_encoder_update(stream_video, settings);
	else
		stream_video = obs_video_encoder_create(id, "Directo (video)", settings, NULL);
	obs_data_release(settings);

	if (!stream_audio) {
		settings = obs_data_create();
		obs_data_set_int(settings, "bitrate", 160);
		stream_audio = obs_audio_encoder_create("ffmpeg_aac", "Directo (audio)", settings, 0, NULL);
		obs_data_release(settings);
	}
	if (!stream) {
		stream = obs_output_create("rtmp_output", "Directo", NULL, NULL);
		if (stream) {
			signal_handler_t *signals = obs_output_get_signal_handler(stream);
			signal_handler_connect(signals, "start", on_stream_start, NULL);
			signal_handler_connect(signals, "stop", on_stream_stop, NULL);
			/* If the connection drops, it tries again for a while. */
			obs_output_set_reconnect_settings(stream, 25, 2);
		}
	}
	if (!stream_video || !stream_audio || !stream)
		return false;

	obs_encoder_set_video(stream_video, obs_get_video());
	obs_encoder_set_audio(stream_audio, obs_get_audio());
	obs_output_set_video_encoder(stream, stream_video);
	obs_output_set_audio_encoder(stream, stream_audio, 0);
	return true;
}

/* Goes live on Twitch with the stream key `key`, at `bitrate` kbps. The
 * connection happens in the background: see ss_stream_state. */
int ss_stream_start(const char *key, int bitrate)
{
	if (!ss_video_encoder())
		return SS_STREAM_NO_ENCODER;
	if (stream && (obs_output_active(stream) || os_atomic_load_bool(&stream_connecting)))
		return SS_OK;
	if (!prepare_stream(bitrate))
		return SS_STREAM_NO_OUTPUT;

	/* The nearest Twitch server, chosen by Twitch. */
	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "service", "Twitch");
	obs_data_set_string(settings, "server", "auto");
	obs_data_set_string(settings, "key", key);
	if (stream_service)
		obs_service_update(stream_service, settings);
	else
		stream_service = obs_service_create("rtmp_common", "Twitch", settings, NULL);
	obs_data_release(settings);
	if (!stream_service)
		return SS_STREAM_NO_OUTPUT;
	obs_output_set_service(stream, stream_service);

	os_atomic_set_long(&stream_stop_code, OBS_OUTPUT_SUCCESS);
	os_atomic_set_bool(&stream_connecting, true);
	if (!obs_output_start(stream)) {
		os_atomic_set_bool(&stream_connecting, false);
		return SS_STREAM_NOT_STARTED;
	}
	return SS_OK;
}

/* Ends the stream (or gives up connecting). */
void ss_stream_stop(void)
{
	if (!stream)
		return;
	if (obs_output_active(stream)) {
		obs_output_stop(stream);
	} else if (os_atomic_load_bool(&stream_connecting)) {
		/* Giving up the connection: whether or not the engine signals it. */
		obs_output_force_stop(stream);
		os_atomic_set_bool(&stream_connecting, false);
	}
}

int ss_stream_state(void)
{
	if (!stream)
		return SS_STREAM_OFF;
	if (os_atomic_load_bool(&stream_connecting))
		return SS_STREAM_CONNECTING;
	if (obs_output_reconnecting(stream))
		return SS_STREAM_RECONNECTING;
	return obs_output_active(stream) ? SS_STREAM_LIVE : SS_STREAM_OFF;
}

/* How the last stream ended (OBS_OUTPUT_SUCCESS or the code of the error) and,
 * if the engine gave one, the reason, in English. */
int ss_stream_result(const char **error)
{
	if (error)
		*error = stream ? obs_output_get_last_error(stream) : NULL;
	return (int)os_atomic_load_long(&stream_stop_code);
}

/* What has been sent: bytes, and frames dropped of the total. */
void ss_stream_stats(uint64_t *bytes, int *dropped, int *total)
{
	*bytes = stream ? obs_output_get_total_bytes(stream) : 0;
	*dropped = stream ? obs_output_get_frames_dropped(stream) : 0;
	*total = stream ? obs_output_get_total_frames(stream) : 0;
}

static void release_stream(void)
{
	if (stream) {
		if (obs_output_active(stream)) {
			obs_output_stop(stream);
			for (int i = 0; i < 500 && obs_output_active(stream); i++)
				os_sleep_ms(10);
		}
		if (obs_output_active(stream) || os_atomic_load_bool(&stream_connecting))
			obs_output_force_stop(stream);
		signal_handler_t *signals = obs_output_get_signal_handler(stream);
		signal_handler_disconnect(signals, "start", on_stream_start, NULL);
		signal_handler_disconnect(signals, "stop", on_stream_stop, NULL);
		obs_output_release(stream);
		stream = NULL;
	}
	if (stream_service) {
		obs_service_release(stream_service);
		stream_service = NULL;
	}
	if (stream_video) {
		obs_encoder_release(stream_video);
		stream_video = NULL;
	}
	if (stream_audio) {
		obs_encoder_release(stream_audio);
		stream_audio = NULL;
	}
}

void ss_engine_stop(void)
{
	/* What uses the picture and the sound goes first. */
	release_stream();
	release_recording();
	stop_audio();
	obs_set_output_source(0, NULL);
	if (screen) {
		obs_source_release(screen);
		screen = NULL;
	}
	if (scene) {
		/* The canvas keeps its own reference to each of its scenes until
		 * the scene is removed from it. */
		obs_source_remove(obs_scene_get_source(scene));
		obs_scene_release(scene);
		scene = NULL;
	}
	/* The sources are destroyed by the video and audio threads: they are given
	 * the time to finish before the engine is shut down. */
	while (obs_wait_for_destroy_queue()) {
	}
	obs_shutdown();
}

/* Draws the canvas inside the preview, as large as it fits and centred. */
static void draw_preview(void *param, uint32_t cx, uint32_t cy)
{
	struct obs_video_info video;

	(void)param;
	if (!obs_get_video_info(&video) || !video.base_width || !video.base_height || !cx || !cy)
		return;

	float scale_x = (float)cx / (float)video.base_width;
	float scale_y = (float)cy / (float)video.base_height;
	float scale = scale_x < scale_y ? scale_x : scale_y;
	int width = (int)((float)video.base_width * scale);
	int height = (int)((float)video.base_height * scale);
	int x = ((int)cx - width) / 2;
	int y = ((int)cy - height) / 2;

	gs_viewport_push();
	gs_projection_push();
	gs_ortho(0.0f, (float)video.base_width, 0.0f, (float)video.base_height, -100.0f, 100.0f);
	gs_set_viewport(x, y, width, height);
	obs_render_main_texture_src_color_only();
	gs_projection_pop();
	gs_viewport_pop();
}

/* A preview that the engine draws on the window `hwnd`. `background` is
 * 0xAABBGGRR. Returns NULL if it could not be created. */
void *ss_preview_create(void *hwnd, uint32_t cx, uint32_t cy, uint32_t background)
{
	struct gs_init_data data = {0};
	data.window.hwnd = hwnd;
	data.cx = cx;
	data.cy = cy;
	data.format = GS_BGRA;
	data.zsformat = GS_ZS_NONE;

	obs_display_t *display = obs_display_create(&data, background);
	if (!display)
		return NULL;

	obs_display_add_draw_callback(display, draw_preview, NULL);
	return display;
}

void ss_preview_resize(void *preview, uint32_t cx, uint32_t cy)
{
	obs_display_resize(preview, cx, cy);
}

void ss_preview_destroy(void *preview)
{
	obs_display_remove_draw_callback(preview, draw_preview, NULL);
	obs_display_destroy(preview);
}
