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
static bool make_vertical_canvas(uint32_t width, uint32_t height);
void ss_spout_register(void);

/* Starts the engine: the horizontal canvas is `width` x `height`, the vertical
 * one the other way round. */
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
	/* The sources of SharkStream itself. */
	ss_spout_register();
	if (!has_input_type("monitor_capture"))
		return SS_MODULES_FAILED;

	if (!make_vertical_canvas(height, width)) {
		blog(LOG_ERROR, "[sharkstream] the vertical canvas could not be made");
		return SS_VIDEO_FAILED;
	}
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

typedef void (*ss_item_fn)(void *param, const char *name, const char *id);

/* Calls `fn` with each option the source offers for its setting `setting`
 * (the enabled ones), in the order of the engine. */
static void list_options(obs_source_t *source, const char *setting, ss_item_fn fn, void *param)
{
	if (!source)
		return;
	obs_properties_t *properties = obs_source_properties(source);
	obs_property_t *list = properties ? obs_properties_get(properties, setting) : NULL;
	if (list && obs_property_get_type(list) == OBS_PROPERTY_LIST &&
	    obs_property_list_format(list) == OBS_COMBO_FORMAT_STRING) {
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

/* The sound devices (SS_LIST_DESKTOP, SS_LIST_MICROPHONE) there are now. */
void ss_list(int kind, ss_item_fn fn, void *param)
{
	list_options(audio_source(kind), "device_id", fn, param);
}

/* ---- Canvases ----
 *
 * Two canvases: the horizontal one (SS_CANVAS_HORIZONTAL, the main canvas of
 * the engine, the one with the sound) and the vertical one (SS_CANVAS_VERTICAL,
 * 1080 x 1920, made here). */

#define SS_CANVAS_HORIZONTAL 0
#define SS_CANVAS_VERTICAL 1

static obs_canvas_t *vertical;

static bool make_vertical_canvas(uint32_t width, uint32_t height)
{
	struct obs_video_info video;
	if (!obs_get_video_info(&video))
		return false;
	video.base_width = width;
	video.base_height = height;
	video.output_width = width;
	video.output_height = height;
	/* Its sources become active when shown, and it keeps its scenes; the sound
	 * is mixed only once, by the horizontal canvas. */
	vertical = obs_canvas_create_private("Vertical", &video, ACTIVATE | SCENE_REF);
	return vertical != NULL;
}

/* The canvas, as a new reference (give it back with obs_canvas_release). */
static obs_canvas_t *canvas_ref(int canvas)
{
	return canvas == SS_CANVAS_VERTICAL ? obs_canvas_get_ref(vertical) : obs_get_main_canvas();
}

static bool canvas_video_info(int canvas, struct obs_video_info *video)
{
	if (canvas == SS_CANVAS_VERTICAL)
		return vertical && obs_canvas_get_video_info(vertical, video);
	return obs_get_video_info(video);
}

static video_t *canvas_video(int canvas)
{
	return canvas == SS_CANVAS_VERTICAL ? (vertical ? obs_canvas_get_video(vertical) : NULL) : obs_get_video();
}

/* ---- Scenes, sources and layers ----
 *
 * The application keeps the description of the scenes and builds them here.
 * Each scene of the application is two scenes of the engine, one per canvas;
 * each of its sources is ONE source of the engine, put in both (two layers, one
 * per canvas, each with its own place and visibility). Scenes, sources and
 * layers are handed out with a reference of the application on each one, given
 * back with ss_scene_destroy, ss_source_release and ss_layer_release. The
 * sources are private, so their names need not be unique; the scenes are on
 * their canvas, which renames a repeated name (only inside the engine). */

/* Whether the engine has the source type `type` (its module loaded). */
bool ss_type_exists(const char *type)
{
	return has_input_type(type);
}

void *ss_scene_create(int canvas, const char *name)
{
	obs_canvas_t *owner = canvas_ref(canvas);
	if (!owner)
		return NULL;
	obs_scene_t *scene = obs_canvas_scene_create(owner, name);
	obs_canvas_release(owner);
	return scene;
}

static obs_source_t *shown_scene(int canvas)
{
	if (canvas == SS_CANVAS_VERTICAL)
		return vertical ? obs_canvas_get_channel(vertical, 0) : NULL;
	return obs_get_output_source(0);
}

/* Puts the scene on its canvas: what its preview, recordings and streams show. */
void ss_scene_show(int canvas, void *scene)
{
	obs_source_t *source = scene ? obs_scene_get_source(scene) : NULL;
	if (canvas == SS_CANVAS_VERTICAL) {
		if (vertical)
			obs_canvas_set_channel(vertical, 0, source);
	} else {
		obs_set_output_source(0, source);
	}
}

/* Gives the scene back (its layers must have been released). */
void ss_scene_destroy(int canvas, void *scene)
{
	obs_source_t *source = obs_scene_get_source(scene);
	obs_source_t *shown = shown_scene(canvas);
	if (shown == source)
		ss_scene_show(canvas, NULL);
	obs_source_release(shown);
	obs_source_remove(source);
	obs_scene_release(scene);
}

/* A new source of type `type`, with the settings `settings_json` (a JSON
 * object; NULL or empty, the defaults). NULL if it could not be made. */
void *ss_source_create(const char *type, const char *name, const char *settings_json)
{
	obs_data_t *settings = settings_json && settings_json[0] ? obs_data_create_from_json(settings_json) : NULL;
	obs_source_t *source = obs_source_create_private(type, name, settings);
	obs_data_release(settings);
	return source;
}

void ss_source_release(void *source)
{
	obs_source_release(source);
}

/* Puts the source on top of the scene: a new layer, or NULL. */
void *ss_layer_add(void *scene, void *source)
{
	obs_sceneitem_t *item = obs_scene_add(scene, source);
	if (item)
		obs_sceneitem_addref(item);
	return item;
}

/* Takes the layer out of its scene and gives it back. */
void ss_layer_remove(void *item)
{
	obs_sceneitem_remove(item);
	obs_sceneitem_release(item);
}

/* Gives the layer back without touching its scene (when the whole scene goes). */
void ss_layer_release(void *item)
{
	obs_sceneitem_release(item);
}

void ss_layer_set_visible(void *item, bool visible)
{
	obs_sceneitem_set_visible(item, visible);
}

/* The place of the layer in the pile: 0 is the bottom one. */
void ss_layer_set_order(void *item, int position)
{
	obs_sceneitem_set_order_position(item, position);
}

/* Puts the picture inside a box centred at (`x`, `y`), `width` by `height`
 * (fractions of the canvas), keeping its shape or, with `stretch`, filling it;
 * turned `rotation` degrees clockwise and mirrored as asked. */
void ss_layer_place(void *item, int canvas, float x, float y, float width, float height, float rotation, bool flip_h,
		    bool flip_v, bool stretch)
{
	struct obs_video_info video;
	if (!canvas_video_info(canvas, &video))
		return;

	struct vec2 bounds, position, scale;
	float box_w = (float)video.base_width * width;
	float box_h = (float)video.base_height * height;
	/* The engine fits the picture first and turns it after: on its side, the
	 * box it fits in is the other way round. */
	bool sideways = fmodf(fabsf(rotation), 180.0f) == 90.0f;
	vec2_set(&bounds, sideways ? box_h : box_w, sideways ? box_w : box_h);
	vec2_set(&position, (float)video.base_width * x, (float)video.base_height * y);
	/* With a box, only the sign of the scale counts: it mirrors. */
	vec2_set(&scale, flip_h ? -1.0f : 1.0f, flip_v ? -1.0f : 1.0f);

	obs_sceneitem_defer_update_begin(item);
	obs_sceneitem_set_alignment(item, OBS_ALIGN_CENTER);
	obs_sceneitem_set_bounds_type(item, stretch ? OBS_BOUNDS_STRETCH : OBS_BOUNDS_SCALE_INNER);
	obs_sceneitem_set_bounds_alignment(item, OBS_ALIGN_CENTER);
	obs_sceneitem_set_bounds(item, &bounds);
	obs_sceneitem_set_scale(item, &scale);
	obs_sceneitem_set_rot(item, rotation);
	obs_sceneitem_set_pos(item, &position);
	obs_sceneitem_defer_update_end(item);
}

void ss_source_set_string(void *source, const char *key, const char *value)
{
	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, key, value);
	obs_source_update(source, settings);
	obs_data_release(settings);
}

void ss_source_set_bool(void *source, const char *key, bool value)
{
	obs_data_t *settings = obs_data_create();
	obs_data_set_bool(settings, key, value);
	obs_source_update(source, settings);
	obs_data_release(settings);
}

/* The settings of the source, as JSON. Give it back with ss_free. */
char *ss_source_settings(void *source)
{
	obs_data_t *settings = obs_source_get_settings(source);
	char *json = bstrdup(obs_data_get_json(settings));
	obs_data_release(settings);
	return json;
}

void ss_free(void *memory)
{
	bfree(memory);
}

/* The options the source offers for its setting `setting`. */
void ss_source_options(void *source, const char *setting, ss_item_fn fn, void *param)
{
	list_options(source, setting, fn, param);
}

/* The size of the picture of the source (0 while it has none). */
void ss_source_size(void *source, uint32_t *width, uint32_t *height)
{
	*width = obs_source_get_width(source);
	*height = obs_source_get_height(source);
}

/* ---- Performance ---- */

static os_cpu_usage_info_t *cpu_usage;

/* How the engine is doing: the share of processor SharkStream uses (0-100),
 * the frames per second it composes, and the frames it could not compose in
 * time out of the total. */
void ss_performance(double *cpu, double *fps, uint32_t *lagged, uint32_t *total)
{
	if (!cpu_usage)
		cpu_usage = os_cpu_usage_info_start();
	*cpu = cpu_usage ? os_cpu_usage_info_query(cpu_usage) : 0.0;
	*fps = obs_get_active_fps();
	*lagged = obs_get_lagged_frames();
	*total = obs_get_total_frames();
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

/* The volume of a sound, as a factor (0 silence, 1 as it comes). */
void ss_audio_set_volume(int which, float volume)
{
	obs_source_t *source = audio_source(which);
	if (source)
		obs_source_set_volume(source, volume);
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

/* Starts recording the canvas `canvas` into the folder `folder` (forward
 * slashes, already created). The path of the new file is written to `path`. */
int ss_recording_start(const char *folder, int canvas, char *path, size_t path_size)
{
	if (path && path_size)
		path[0] = '\0';
	if (!ss_video_encoder())
		return SS_RECORDING_NO_ENCODER;
	if (!prepare_recording())
		return SS_RECORDING_NO_OUTPUT;
	if (obs_output_active(recording))
		return SS_OK;
	video_t *video = canvas_video(canvas);
	if (!video)
		return SS_RECORDING_NO_OUTPUT;
	/* The encoder takes the picture of the chosen canvas (it is not running). */
	obs_encoder_set_video(recording_video, video);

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
	/* The scenes were given back by the application already. */
	obs_set_output_source(0, NULL);
	if (vertical) {
		obs_canvas_set_channel(vertical, 0, NULL);
		obs_canvas_remove(vertical);
		obs_canvas_release(vertical);
		vertical = NULL;
	}
	if (cpu_usage) {
		os_cpu_usage_info_destroy(cpu_usage);
		cpu_usage = NULL;
	}
	/* The sources are destroyed by the video and audio threads: they are given
	 * the time to finish before the engine is shut down. */
	while (obs_wait_for_destroy_queue()) {
	}
	obs_shutdown();
}

/* ---- Previews ----
 *
 * A preview is a display of the engine drawing one canvas on a window of the
 * application, plus the box of the chosen source, which the application
 * updates while it is moved (from its thread) and the engine draws (from its
 * own). The box is kept in atomic values, like the sound peaks: at worst one
 * frame mixes an old corner with a new one. */

#define SS_BOX_SHOWN 1
#define SS_BOX_HANDLES 2

struct preview {
	obs_display_t *display;
	int canvas;
	/* SS_BOX_SHOWN and SS_BOX_HANDLES (not on a locked source). */
	volatile long box_flags;
	/* The box of the chosen source, in pixels of the canvas: the bits of four
	 * floats. */
	volatile long box[4];
};

/* Fills a rectangle in pixels of the canvas with the current solid colour. */
static void fill_rect(float x, float y, float cx, float cy)
{
	if (cx <= 0.0f || cy <= 0.0f)
		return;
	gs_matrix_push();
	gs_matrix_translate3f(x, y, 0.0f);
	gs_draw_quadf(NULL, 0, cx, cy);
	gs_matrix_pop();
}

/* The box of the chosen source: a thin frame in the colour of the brand, with
 * a square at each corner. `pixel` is the size of a pixel of the screen in
 * pixels of the canvas. */
static void draw_box(const float box[4], bool handles, float pixel)
{
	gs_effect_t *solid = obs_get_base_effect(OBS_EFFECT_SOLID);
	gs_eparam_t *color = gs_effect_get_param_by_name(solid, "color");
	struct vec4 accent;
	/* #4FC3D1, the accent of the theme. */
	vec4_set(&accent, 0x4F / 255.0f, 0xC3 / 255.0f, 0xD1 / 255.0f, 1.0f);

	float x0 = box[0], y0 = box[1], x1 = box[2], y1 = box[3];
	float line = 2.0f * pixel;
	float handle = 9.0f * pixel;

	gs_effect_set_vec4(color, &accent);
	while (gs_effect_loop(solid, "Solid")) {
		fill_rect(x0 - line / 2, y0 - line / 2, x1 - x0 + line, line);
		fill_rect(x0 - line / 2, y1 - line / 2, x1 - x0 + line, line);
		fill_rect(x0 - line / 2, y0 - line / 2, line, y1 - y0 + line);
		fill_rect(x1 - line / 2, y0 - line / 2, line, y1 - y0 + line);
		if (handles) {
			float corners[4][2] = {{x0, y0}, {x1, y0}, {x0, y1}, {x1, y1}};
			for (int i = 0; i < 4; i++)
				fill_rect(corners[i][0] - handle / 2, corners[i][1] - handle / 2, handle, handle);
		}
	}
}

/* Draws a canvas inside its preview, as large as it fits and centred, and the
 * box of the chosen source over it. */
static void draw_preview(void *param, uint32_t cx, uint32_t cy)
{
	struct preview *preview = param;
	struct obs_video_info video;

	if (!canvas_video_info(preview->canvas, &video) || !video.base_width || !video.base_height || !cx || !cy)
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
	if (preview->canvas == SS_CANVAS_VERTICAL)
		obs_render_canvas_texture_src_color_only(vertical);
	else
		obs_render_main_texture_src_color_only();

	long flags = os_atomic_load_long(&preview->box_flags);
	bool has_box = (flags & SS_BOX_SHOWN) != 0;
	bool handles = (flags & SS_BOX_HANDLES) != 0;
	float box[4];
	for (int i = 0; i < 4; i++)
		box[i] = load_peak(&preview->box[i]);
	if (has_box && scale > 0.0f)
		draw_box(box, handles, 1.0f / scale);

	gs_projection_pop();
	gs_viewport_pop();
}

/* A preview of the canvas `canvas` that the engine draws on the window
 * `hwnd`. `background` is 0xAABBGGRR. Returns NULL if it could not be created. */
void *ss_preview_create(void *hwnd, uint32_t cx, uint32_t cy, uint32_t background, int canvas)
{
	struct gs_init_data data = {0};
	data.window.hwnd = hwnd;
	data.cx = cx;
	data.cy = cy;
	data.format = GS_BGRA;
	data.zsformat = GS_ZS_NONE;

	struct preview *preview = bzalloc(sizeof(*preview));
	preview->canvas = canvas;
	preview->display = obs_display_create(&data, background);
	if (!preview->display) {
		bfree(preview);
		return NULL;
	}

	obs_display_add_draw_callback(preview->display, draw_preview, preview);
	return preview;
}

void ss_preview_resize(void *handle, uint32_t cx, uint32_t cy)
{
	struct preview *preview = handle;
	obs_display_resize(preview->display, cx, cy);
}

/* The box of the chosen source (in pixels of the canvas), or none. */
void ss_preview_set_box(void *handle, bool show, bool handles, float x0, float y0, float x1, float y1)
{
	struct preview *preview = handle;
	store_peak(&preview->box[0], x0);
	store_peak(&preview->box[1], y0);
	store_peak(&preview->box[2], x1);
	store_peak(&preview->box[3], y1);
	os_atomic_set_long(&preview->box_flags, (show ? SS_BOX_SHOWN : 0) | (handles ? SS_BOX_HANDLES : 0));
}

void ss_preview_destroy(void *handle)
{
	struct preview *preview = handle;
	obs_display_remove_draw_callback(preview->display, draw_preview, preview);
	obs_display_destroy(preview->display);
	bfree(preview);
}
