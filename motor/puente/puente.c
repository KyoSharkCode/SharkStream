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

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#endif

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
	/* The browser source (Chromium Embedded Framework). */
	"obs-browser",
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

/* The mixes of the engine. The first one, with everything, is what the stream and
 * the first track of the recordings have; the others, one sound each. */
#define SS_MIX_ALL 0
#define SS_MIX_MICROPHONE 1
#define SS_MIX_DESKTOP 2

struct audio {
	obs_source_t *source;
	obs_volmeter_t *meter;
	/* The loudest peak of the last update on each side (left and right), in
	 * dB: the bits of a float, since the meter writes it from the audio
	 * thread. */
	volatile long peaks[2];
};

static struct audio audio[SS_AUDIO_COUNT];

/* The recording: its encoders and output are made on the first recording and
 * kept for the next ones. */
static const char *video_encoder_id;
static obs_encoder_t *recording_video;
/* The sound: everything together and, if asked for, each one in its own track. */
#define SS_TRACK_COUNT 3
static obs_encoder_t *recording_audio[SS_TRACK_COUNT];
/* How many tracks the encoders were made for. */
static int recording_tracks;
/* When its first picture was, in the clock of the engine (0: not yet). */
static volatile uint64_t recording_began;
static obs_output_t *recording;
/* The code of the last stop of the recording (OBS_OUTPUT_…). */
static volatile long recording_stop_code;

/* The live stream. */
static obs_encoder_t *stream_video;
static obs_encoder_t *stream_audio;
static obs_service_t *stream_service;
static obs_output_t *stream;
/* Between the start and the connection (or its failure). */
static volatile bool stream_connecting;
static volatile long stream_stop_code;

/* The picture an encoder was made for: its canvas and the size of the video.
 * An encoder that has started once may refuse another one, so it is made again
 * when this changes. */
struct picture {
	int canvas;
	uint32_t width;
	uint32_t height;
};

static struct picture recording_picture;
static struct picture stream_picture;

static bool same_picture(const struct picture *a, const struct picture *b)
{
	return a->canvas == b->canvas && a->width == b->width && a->height == b->height;
}

static void on_log(int level, const char *format, va_list args, void *param)
{
	char text[4096];

	(void)param;
	vsnprintf(text, sizeof(text), format, args);
	if (log_fn)
		log_fn(level, text, log_param);
}

/* The program broke, or the engine gives up. What the engine tells (where, and how
 * it got there) goes to the log line by line, without the other threads and the
 * list of libraries, and the program ends here: nothing of it can be trusted. */
static void on_crash(const char *format, va_list args, void *param)
{
	static char text[65536];
	int threads = 0;

	(void)param;
	vsnprintf(text, sizeof(text), format, args);
	if (log_fn)
		log_fn(LOG_ERROR, "[sharkstream] the program broke:", log_param);
	for (char *line = strtok(text, "\r\n"); line; line = strtok(NULL, "\r\n")) {
		if (strncmp(line, "Thread ", 7) == 0 && ++threads > 1)
			break;
		if (log_fn)
			log_fn(LOG_ERROR, line, log_param);
	}
#ifdef _WIN32
	TerminateProcess(GetCurrentProcess(), 70);
#endif
}

/* Everything libobs logs goes to `fn`, already formatted. It may be called from
 * any thread. */
void ss_set_log(ss_log_fn fn, void *param)
{
	log_fn = fn;
	log_param = param;
	base_set_log_handler(on_log, NULL);
	base_set_crash_handler(on_crash, NULL);
#ifdef _WIN32
	obs_init_win32_crash_handler();
#endif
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

	/* The browser source draws with the graphics card, as in OBS by default. */
	obs_data_t *private_data = obs_get_private_data();
	obs_data_set_bool(private_data, "BrowserHWAccel", true);
	obs_data_release(private_data);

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
/* Our stroke and glow (brillo.c). */
void ss_brillo_register(void);
void ss_brillo_release(void);
/* The recording of one source without background (sin_fondo.c). */
void ss_transparent_register(void);
bool ss_transparent_active(void);
void ss_transparent_release(void);
void ss_transparent_unregister(void);
static void stop_previews(void);
static void make_transitions(void);
static void release_transitions(void);
static void size_transitions(void);
static void release_recording(void);
static void release_stream(void);

/* What a canvas of `width` x `height` asks of the engine. */
static struct obs_video_info video_settings(uint32_t width, uint32_t height, uint32_t fps)
{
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
	return video;
}

/* Starts the engine: the horizontal canvas is `width` x `height`, the vertical
 * one the other way round. */
int ss_engine_start(const char *locale, const char *config_dir, const char *base_dir, uint32_t width, uint32_t height,
		    uint32_t fps, int *detail)
{
	if (detail)
		*detail = 0;

	if (!obs_startup(locale, config_dir, NULL))
		return SS_STARTUP_FAILED;

	struct obs_video_info video = video_settings(width, height, fps);
	int result = obs_reset_video(&video);
	if (result != OBS_VIDEO_SUCCESS) {
		if (detail)
			*detail = result;
		return SS_VIDEO_FAILED;
	}

	/* After the video: its thread looks at the pictures from the start (see
	 * hold_sound). */
	struct obs_audio_info audio = {0};
	audio.samples_per_sec = 48000;
	audio.speakers = SPEAKERS_STEREO;
	if (!obs_reset_audio(&audio))
		return SS_AUDIO_FAILED;

	int loaded = load_modules(base_dir);
	blog(LOG_INFO, "[sharkstream] %d modules loaded", loaded);
	/* The sources of SharkStream itself. */
	ss_spout_register();
	ss_brillo_register();
	ss_transparent_register();
	if (!has_input_type("monitor_capture"))
		return SS_MODULES_FAILED;

	if (!make_vertical_canvas(height, width)) {
		blog(LOG_ERROR, "[sharkstream] the vertical canvas could not be made");
		return SS_VIDEO_FAILED;
	}
	make_transitions();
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
 * the same size the other way round, made here). */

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
	 * is mixed only once, by the horizontal canvas. Not a private canvas: the
	 * engine forgets those when the video is made again (it goes through them by
	 * their names) and is left with the address of a picture it has freed. If
	 * the one of the horizontal canvas lands there, it is freed as if it were
	 * the vertical one. */
	vertical = obs_canvas_create("Vertical", &video, ACTIVATE | SCENE_REF);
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

/* While the video is made again, the engine destroys a lock (mixes_mutex) that the
 * thread of the sound takes all the time, and makes a new one. If that thread is
 * using it then, the program breaks or its sound stops for good, and a recording
 * never ends. So it is stopped first where it holds nothing: in a task of ours,
 * which the engine runs at the end of each piece of sound. It catches up later. */
static os_event_t *sound_held;
static os_event_t *sound_free;

static void wait_held(void *param)
{
	(void)param;
	os_event_signal(sound_held);
	os_event_wait(sound_free);
}

static void let_sound_go(void)
{
	os_event_signal(sound_free);
}

/* False if the thread did not come, in which case it is not held. */
static bool hold_sound(void)
{
	if (!sound_held && os_event_init(&sound_held, OS_EVENT_TYPE_MANUAL) != 0)
		return false;
	if (!sound_free && os_event_init(&sound_free, OS_EVENT_TYPE_MANUAL) != 0)
		return false;
	os_event_reset(sound_held);
	os_event_reset(sound_free);
	obs_queue_task(OBS_TASK_AUDIO, wait_held, NULL, false);
	if (os_event_timedwait(sound_held, 5000) == 0)
		return true;
	let_sound_go();
	return false;
}

/* Gives the canvases a new size, with the engine running: the horizontal one is
 * `width` x `height`, the vertical one the other way round. Never during a
 * recording or a stream. The layers keep the pixels they had: the application
 * places them again afterwards. If it cannot be done, the canvases stay as they
 * were and the code of the engine is returned (0: done). */
int ss_canvas_resize(uint32_t width, uint32_t height)
{
	struct obs_video_info before;
	if (!obs_get_video_info(&before))
		return OBS_VIDEO_FAIL;
	if (before.base_width == width && before.base_height == height)
		return OBS_VIDEO_SUCCESS;
	if ((recording && obs_output_active(recording)) || (stream && obs_output_active(stream)) ||
	    os_atomic_load_bool(&stream_connecting) || ss_transparent_active())
		return OBS_VIDEO_CURRENTLY_ACTIVE;

	/* The encoders read the pictures that are about to go. */
	release_stream();
	release_recording();
	/* The previews look at the canvases on the graphics thread, and they begin
	 * again when the window asks for them. */
	stop_previews();
	if (!hold_sound()) {
		blog(LOG_ERROR, "[sharkstream] the sound did not stop: the canvases stay as they were");
		return OBS_VIDEO_FAIL;
	}

	struct obs_video_info video = video_settings(width, height, before.fps_num);
	int result = obs_reset_video(&video);
	if (result != OBS_VIDEO_SUCCESS) {
		blog(LOG_ERROR, "[sharkstream] the canvas could not be %u x %u (%d)", width, height, result);
		video = video_settings(before.base_width, before.base_height, before.fps_num);
		obs_reset_video(&video);
	}
	/* The engine keeps the other canvases as they were. */
	uint32_t wide = video.base_width;
	video.base_width = video.output_width = video.base_height;
	video.base_height = video.output_height = wide;
	if (vertical && !obs_canvas_reset_video(vertical, &video))
		blog(LOG_ERROR, "[sharkstream] the vertical canvas could not change its size");
	let_sound_go();
	size_transitions();
	return result;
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

/* ---- Transitions ----
 *
 * Each canvas shows a transition (on its channel 0), and the transition shows
 * the scene: changing scene starts the transition towards the new one. They
 * are made here when the engine starts (a cut) and replaced by
 * ss_transition_configure. */

/* Kinds of ss_transition_configure. */
#define SS_TRANSITION_CUT 0
#define SS_TRANSITION_FADE 1
#define SS_TRANSITION_STINGER 2

static obs_source_t *transitions[2];
static uint32_t transition_duration = 300;

static void put_on_canvas(int canvas, obs_source_t *source)
{
	if (canvas == SS_CANVAS_VERTICAL) {
		if (vertical)
			obs_canvas_set_channel(vertical, 0, source);
	} else {
		obs_set_output_source(0, source);
	}
}

/* A transition of `kind` for the canvas, the size of the canvas. */
static obs_source_t *make_transition(int canvas, int kind, const char *stinger, uint32_t point, bool in_frames)
{
	const char *type = kind == SS_TRANSITION_STINGER ? "obs_stinger_transition"
			   : kind == SS_TRANSITION_FADE  ? "fade_transition"
							 : "cut_transition";
	obs_data_t *settings = obs_data_create();
	if (kind == SS_TRANSITION_STINGER) {
		obs_data_set_string(settings, "path", stinger ? stinger : "");
		/* The moment the scene changes under the video, in milliseconds
		 * (tp_type 0) or in frames of the video (1). */
		obs_data_set_int(settings, "tp_type", in_frames ? 1 : 0);
		obs_data_set_int(settings, "transition_point", point);
		obs_data_set_bool(settings, "hw_decode", true);
		obs_data_set_bool(settings, "preload", true);
	}
	obs_source_t *transition =
		obs_source_create_private(type, canvas == SS_CANVAS_VERTICAL ? "Transición vertical" : "Transición", settings);
	obs_data_release(settings);
	if (!transition)
		return NULL;

	struct obs_video_info video;
	if (canvas_video_info(canvas, &video))
		obs_transition_set_size(transition, video.base_width, video.base_height);
	obs_transition_set_alignment(transition, OBS_ALIGN_CENTER);
	obs_transition_set_scale_type(transition, OBS_TRANSITION_SCALE_ASPECT);
	/* What sounds inside (a camera, a stinger) is not the microphone. */
	obs_source_set_audio_mixers(transition, 1 << SS_MIX_ALL | 1 << SS_MIX_DESKTOP);
	return transition;
}

/* The transitions are as large as their canvas, which may have changed. */
static void size_transitions(void)
{
	for (int canvas = 0; canvas < 2; canvas++) {
		struct obs_video_info video;
		if (transitions[canvas] && canvas_video_info(canvas, &video))
			obs_transition_set_size(transitions[canvas], video.base_width, video.base_height);
	}
}

static void make_transitions(void)
{
	for (int canvas = 0; canvas < 2; canvas++) {
		transitions[canvas] = make_transition(canvas, SS_TRANSITION_CUT, NULL, 0, false);
		put_on_canvas(canvas, transitions[canvas]);
	}
}

static void release_transitions(void)
{
	for (int canvas = 0; canvas < 2; canvas++) {
		put_on_canvas(canvas, NULL);
		if (transitions[canvas]) {
			obs_transition_set(transitions[canvas], NULL);
			obs_source_release(transitions[canvas]);
			transitions[canvas] = NULL;
		}
	}
}

/* Changes the transition of both canvases: a cut, a fade of `duration_ms`, or
 * the stinger videos (`stinger_v` empty: the vertical canvas uses `stinger_h`
 * too) changing the scene at `point` (milliseconds, or frames if `in_frames`).
 * Returns false if one could not be made (the old one stays). */
bool ss_transition_configure(int kind, uint32_t duration_ms, const char *stinger_h, const char *stinger_v,
			     uint32_t point, bool in_frames)
{
	bool done = true;
	transition_duration = duration_ms ? duration_ms : 300;
	for (int canvas = 0; canvas < 2; canvas++) {
		const char *stinger = canvas == SS_CANVAS_VERTICAL && stinger_v && stinger_v[0] ? stinger_v : stinger_h;
		obs_source_t *transition = make_transition(canvas, kind, stinger, point, in_frames);
		if (!transition) {
			done = false;
			continue;
		}
		/* The new one starts showing what the old one shows. */
		obs_source_t *shown = transitions[canvas] ? obs_transition_get_active_source(transitions[canvas]) : NULL;
		obs_transition_set(transition, shown);
		obs_source_release(shown);
		put_on_canvas(canvas, transition);
		if (transitions[canvas]) {
			obs_transition_set(transitions[canvas], NULL);
			obs_source_release(transitions[canvas]);
		}
		transitions[canvas] = transition;
	}
	return done;
}

/* Puts the scene on its canvas, through its transition: what its preview,
 * recordings and streams show. With `instant`, without the transition (the
 * first scene, or none). */
void ss_scene_show(int canvas, void *scene, bool instant)
{
	obs_source_t *source = scene ? obs_scene_get_source(scene) : NULL;
	obs_source_t *transition = transitions[canvas];
	if (!transition) {
		put_on_canvas(canvas, source);
		return;
	}
	if (instant || !source)
		obs_transition_set(transition, source);
	else
		obs_transition_start(transition, OBS_TRANSITION_MODE_AUTO, transition_duration, source);
}

/* Gives the scene back (its layers must have been released). The transition
 * keeps its own reference while it still shows it. */
void ss_scene_destroy(int canvas, void *scene)
{
	(void)canvas;
	obs_source_t *source = obs_scene_get_source(scene);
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

/* One more reference to a source, for another scene that shows it too: given
 * back with ss_source_release like the first one. */
void *ss_source_share(void *source)
{
	return obs_source_get_ref(source);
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
		    bool flip_v, bool stretch, int crop_left, int crop_top, int crop_right, int crop_bottom)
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
	/* In pixels of the picture of the source, before it is turned. */
	struct obs_sceneitem_crop crop = {crop_left, crop_top, crop_right, crop_bottom};

	obs_sceneitem_defer_update_begin(item);
	obs_sceneitem_set_crop(item, &crop);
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

void ss_source_set_int(void *source, const char *key, long long value)
{
	obs_data_t *settings = obs_data_create();
	obs_data_set_int(settings, key, value);
	obs_source_update(source, settings);
	obs_data_release(settings);
}

/* Presses a button among the properties of the source (the reload of the
 * browser source, for example). */
bool ss_source_press(void *source, const char *button)
{
	bool pressed = false;
	obs_properties_t *properties = obs_source_properties(source);
	obs_property_t *property = properties ? obs_properties_get(properties, button) : NULL;
	if (property && obs_property_get_type(property) == OBS_PROPERTY_BUTTON) {
		obs_property_button_clicked(property, source);
		pressed = true;
	}
	obs_properties_destroy(properties);
	return pressed;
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

	(void)magnitude;
	(void)input_peak;
	/* The mix is stereo: two channels. */
	for (int i = 0; i < 2; i++)
		store_peak(&entry->peaks[i], peak[i]);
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

	for (int i = 0; i < 2; i++)
		store_peak(&entry->peaks[i], -INFINITY);

	obs_data_t *settings = obs_data_create();
	obs_data_set_string(settings, "device_id", device_or_default(device_id));
	entry->source = obs_source_create(type, name, settings, NULL);
	obs_data_release(settings);
	if (!entry->source)
		return false;

	obs_source_set_audio_mixers(entry->source, 1 << SS_MIX_ALL | 1 << (which == SS_AUDIO_MICROPHONE ? SS_MIX_MICROPHONE
														      : SS_MIX_DESKTOP));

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

/* The loudest peak of the last moment on one side (0 left, 1 right), in dB
 * (-inf in silence, 0 at most). */
float ss_audio_peak(int which, int channel)
{
	if (channel < 0 || channel > 1 || !audio_source(which))
		return -INFINITY;
	return load_peak(&audio[which].peaks[channel]);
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

/* The encoder takes the picture of a canvas, at the size asked for: if it is not
 * the size of the canvas, the graphics card scales it. */
static bool give_picture(obs_encoder_t *encoder, const struct picture *picture)
{
	video_t *video = canvas_video(picture->canvas);
	const struct video_output_info *info = video ? video_output_get_info(video) : NULL;
	if (!info)
		return false;
	bool scaled = info->width != picture->width || info->height != picture->height;
	obs_encoder_set_video(encoder, video);
	obs_encoder_set_gpu_scale_type(encoder, scaled ? OBS_SCALE_BICUBIC : OBS_SCALE_DISABLE);
	obs_encoder_set_scaled_size(encoder, scaled ? picture->width : 0, scaled ? picture->height : 0);
	return true;
}

/* ---- Recording ---- */

static void on_recording_stop(void *param, calldata_t *data)
{
	(void)param;
	os_atomic_set_long(&recording_stop_code, (long)calldata_int(data, "code"));
}

/* Notes when the first picture was, to check that what is recorded at the same
 * time begins with it. */
static void on_recording_packet(obs_output_t *output, struct encoder_packet *packet, struct encoder_packet_time *when,
				void *param)
{
	(void)output;
	(void)param;
	if (!recording_began && packet->type == OBS_ENCODER_VIDEO && when)
		recording_began = when->cts;
}

/* `names` are those of the tracks, which the editors show: the one of everything,
 * the microphone and the computer. */
static bool prepare_recording(const char *const names[SS_TRACK_COUNT])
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
	bool tracks_made = true;
	for (int i = 0; i < recording_tracks; i++) {
		recording_audio[i] = obs_audio_encoder_create("ffmpeg_aac", names[i], settings, SS_MIX_ALL + i, NULL);
		tracks_made = tracks_made && recording_audio[i];
	}
	obs_data_release(settings);

	/* The file is written by a process of its own (obs-ffmpeg-mux), and the
	 * recording only counts as stopped once that process has closed it. */
	recording = obs_output_create("ffmpeg_muxer", "Grabación", NULL, NULL);
	if (!recording_video || !tracks_made || !recording) {
		/* Nothing half made is kept: the next recording starts afresh. */
		release_recording();
		return false;
	}

	obs_output_set_video_encoder(recording, recording_video);
	for (int i = 0; i < recording_tracks; i++) {
		obs_encoder_set_audio(recording_audio[i], obs_get_audio());
		obs_output_set_audio_encoder(recording, recording_audio[i], (size_t)i);
	}
	obs_output_add_packet_callback(recording, on_recording_packet, NULL);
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
		obs_output_remove_packet_callback(recording, on_recording_packet, NULL);
		obs_output_release(recording);
		recording = NULL;
	}
	if (recording_video) {
		obs_encoder_release(recording_video);
		recording_video = NULL;
	}
	for (int i = 0; i < SS_TRACK_COUNT; i++) {
		obs_encoder_release(recording_audio[i]);
		recording_audio[i] = NULL;
	}
	video_encoder_id = NULL;
}

/* Starts recording the canvas `canvas`, as a video of `width` x `height`, into
 * the folder `folder` (forward slashes, already created). With `tracks`, the
 * microphone and the sound of the computer also go apart, each in its track; the
 * three names are for the tracks. The path of the new file is written to
 * `path`. */
int ss_recording_start(const char *folder, int canvas, uint32_t width, uint32_t height, bool tracks,
		       const char *all_name, const char *microphone_name, const char *desktop_name, char *path,
		       size_t path_size)
{
	if (path && path_size)
		path[0] = '\0';
	if (!ss_video_encoder())
		return SS_RECORDING_NO_ENCODER;
	if (recording && obs_output_active(recording))
		return SS_OK;
	struct picture wanted = {canvas, width, height};
	const char *const names[SS_TRACK_COUNT] = {all_name, microphone_name, desktop_name};
	const int count = tracks ? SS_TRACK_COUNT : 1;
	if (!same_picture(&wanted, &recording_picture) || count != recording_tracks)
		release_recording();
	recording_picture = wanted;
	recording_tracks = count;
	recording_began = 0;
	if (!prepare_recording(names) || !give_picture(recording_video, &wanted))
		return SS_RECORDING_NO_OUTPUT;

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

/* When its first picture was, in the clock of the engine (0: not yet). */
uint64_t ss_recording_began(void)
{
	return recording_began;
}

/* One is about to start: what is known of the one before is of no use. */
void ss_recording_expect(void)
{
	recording_began = 0;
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

/* A name for a new file, with the date and the time: `name` 2027-01-31
 * 21-05-09.`extension`. */
void ss_file_name(const char *name, const char *extension, char *out, size_t size)
{
	char *date = os_generate_formatted_filename(extension, true, "%CCYY-%MM-%DD %hh-%mm-%ss");
	snprintf(out, size, "%s %s", name, date);
	bfree(date);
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

	if (!give_picture(stream_video, &stream_picture))
		return false;
	obs_encoder_set_audio(stream_audio, obs_get_audio());
	obs_output_set_video_encoder(stream, stream_video);
	obs_output_set_audio_encoder(stream, stream_audio, 0);
	return true;
}

/* Goes live on Twitch with the stream key `key`: the horizontal canvas, as a
 * video of `width` x `height` at `bitrate` kbps. The connection happens in the
 * background: see ss_stream_state. */
int ss_stream_start(const char *key, uint32_t width, uint32_t height, int bitrate)
{
	if (!ss_video_encoder())
		return SS_STREAM_NO_ENCODER;
	if (stream && (obs_output_active(stream) || os_atomic_load_bool(&stream_connecting)))
		return SS_OK;
	struct picture wanted = {SS_CANVAS_HORIZONTAL, width, height};
	if (!same_picture(&wanted, &stream_picture))
		release_stream();
	stream_picture = wanted;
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

/* ---- Sleep ---- */

static os_inhibit_t *awake_request;

/* Keeps the computer (and its screen) from going to sleep, or lets it again.
 * Always from the same thread: Windows keeps the request per thread. */
void ss_keep_awake(bool awake)
{
	if (!awake_request)
		awake_request = os_inhibit_sleep_create("SharkStream");
	os_inhibit_sleep_set_active(awake_request, awake);
}

void ss_engine_stop(void)
{
	os_inhibit_sleep_destroy(awake_request);
	awake_request = NULL;
	/* What uses the picture and the sound goes first. */
	stop_previews();
	ss_transparent_release();
	release_stream();
	release_recording();
	stop_audio();
	/* The scenes were given back by the application already. */
	release_transitions();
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
	ss_brillo_release();
	ss_transparent_unregister();
	obs_shutdown();
}

/* ---- Previews ----
 *
 * The application paints each canvas itself, as one more picture of its window
 * (so its menus and lists can go over it). For that, after each frame the
 * engine draws every canvas the application asks for into a texture of the size
 * of its preview, copies it to memory through a staging surface (the one of the
 * frame before, so the graphics card never waits) and leaves it for the
 * application, which takes it with ss_preview_frame. */

#define SS_CANVAS_COUNT 2

struct reader {
	/* The size the application wants (0: not now), set from its thread. */
	volatile long want_width;
	volatile long want_height;
	/* Graphics thread only. */
	gs_texrender_t *texrender;
	gs_stagesurf_t *stage[2];
	bool staged[2];
	int next;
	uint32_t width;
	uint32_t height;
	/* The last picture, RGBA, guarded by `lock` (a spin lock: the copies are
	 * short). */
	volatile long lock;
	uint8_t *frame;
	size_t frame_size;
	uint32_t frame_width;
	uint32_t frame_height;
	volatile long frame_id;
};

static struct reader readers[SS_CANVAS_COUNT];
static uint64_t reader_frame_time;
static bool readers_started;

static void lock_reader(struct reader *reader)
{
	while (!os_atomic_compare_swap_long(&reader->lock, 0, 1))
		;
}

static void unlock_reader(struct reader *reader)
{
	os_atomic_set_long(&reader->lock, 0);
}

static void drop_reader_surfaces(struct reader *reader)
{
	if (reader->texrender) {
		gs_texrender_destroy(reader->texrender);
		reader->texrender = NULL;
	}
	for (int i = 0; i < 2; i++) {
		if (reader->stage[i]) {
			gs_stagesurface_destroy(reader->stage[i]);
			reader->stage[i] = NULL;
		}
		reader->staged[i] = false;
	}
	reader->width = reader->height = 0;
}

/* Copies the picture staged the frame before into the memory of the reader. */
static void take_staged(struct reader *reader)
{
	int previous = 1 - reader->next;
	if (!reader->staged[previous])
		return;
	uint8_t *data;
	uint32_t linesize;
	if (!gs_stagesurface_map(reader->stage[previous], &data, &linesize))
		return;
	size_t row = (size_t)reader->width * 4;
	size_t size = row * reader->height;
	lock_reader(reader);
	if (reader->frame_size < size) {
		bfree(reader->frame);
		reader->frame = bmalloc(size);
		reader->frame_size = size;
	}
	for (uint32_t y = 0; y < reader->height; y++)
		memcpy(reader->frame + row * y, data + (size_t)linesize * y, row);
	reader->frame_width = reader->width;
	reader->frame_height = reader->height;
	os_atomic_inc_long(&reader->frame_id);
	unlock_reader(reader);
	gs_stagesurface_unmap(reader->stage[previous]);
}

/* Draws the canvas into the texture of the reader and stages it. */
static void draw_reader(struct reader *reader, int canvas)
{
	struct obs_video_info video;
	if (!canvas_video_info(canvas, &video) || !video.base_width || !video.base_height)
		return;

	gs_texrender_reset(reader->texrender);
	if (!gs_texrender_begin(reader->texrender, reader->width, reader->height))
		return;
	struct vec4 black;
	vec4_zero(&black);
	gs_clear(GS_CLEAR_COLOR, &black, 0.0f, 0);
	gs_ortho(0.0f, (float)video.base_width, 0.0f, (float)video.base_height, -100.0f, 100.0f);
	gs_blend_state_push();
	gs_blend_function(GS_BLEND_ONE, GS_BLEND_ZERO);
	if (canvas == SS_CANVAS_VERTICAL)
		obs_render_canvas_texture_src_color_only(vertical);
	else
		obs_render_main_texture_src_color_only();
	gs_blend_state_pop();
	gs_texrender_end(reader->texrender);

	gs_stage_texture(reader->stage[reader->next], gs_texrender_get_texture(reader->texrender));
	reader->staged[reader->next] = true;
	reader->next = 1 - reader->next;
}

/* After each frame of the engine (graphics thread). */
static void on_rendered(void *param)
{
	(void)param;
	/* The engine calls it once for each picture it draws: the two canvases and
	 * the one without background. Once a frame is enough. */
	uint64_t frame_time = obs_get_video_frame_time();
	if (frame_time == reader_frame_time)
		return;
	reader_frame_time = frame_time;
	for (int canvas = 0; canvas < SS_CANVAS_COUNT; canvas++) {
		struct reader *reader = &readers[canvas];
		uint32_t width = (uint32_t)os_atomic_load_long(&reader->want_width);
		uint32_t height = (uint32_t)os_atomic_load_long(&reader->want_height);
		if (!width || !height) {
			if (reader->texrender)
				drop_reader_surfaces(reader);
			continue;
		}
		if (width != reader->width || height != reader->height || !reader->texrender) {
			drop_reader_surfaces(reader);
			reader->texrender = gs_texrender_create(GS_RGBA, GS_ZS_NONE);
			reader->stage[0] = gs_stagesurface_create(width, height, GS_RGBA);
			reader->stage[1] = gs_stagesurface_create(width, height, GS_RGBA);
			reader->width = width;
			reader->height = height;
			reader->next = 0;
			if (!reader->texrender || !reader->stage[0] || !reader->stage[1]) {
				drop_reader_surfaces(reader);
				continue;
			}
		}
		take_staged(reader);
		draw_reader(reader, canvas);
	}
}

static void start_previews(void)
{
	if (!readers_started) {
		obs_add_main_rendered_callback(on_rendered, NULL);
		readers_started = true;
	}
}

static void stop_previews(void)
{
	if (!readers_started)
		return;
	obs_remove_main_rendered_callback(on_rendered, NULL);
	readers_started = false;
	obs_enter_graphics();
	for (int canvas = 0; canvas < SS_CANVAS_COUNT; canvas++)
		drop_reader_surfaces(&readers[canvas]);
	obs_leave_graphics();
	for (int canvas = 0; canvas < SS_CANVAS_COUNT; canvas++) {
		bfree(readers[canvas].frame);
		memset(&readers[canvas], 0, sizeof(readers[canvas]));
	}
}

/* The size, in pixels, of the preview of a canvas (0 x 0: none now). */
void ss_preview_request(int canvas, uint32_t width, uint32_t height)
{
	if (canvas < 0 || canvas >= SS_CANVAS_COUNT)
		return;
	start_previews();
	os_atomic_set_long(&readers[canvas].want_width, (long)width);
	os_atomic_set_long(&readers[canvas].want_height, (long)height);
}

/* The last picture of a canvas, if it is newer than `seen`: RGBA, copied into
 * `out` (`capacity` bytes) with its size in `width` and `height`. Returns its
 * number (the same `seen` if there is nothing new, or if it does not fit). */
long ss_preview_frame(int canvas, long seen, uint8_t *out, size_t capacity, uint32_t *width, uint32_t *height)
{
	if (canvas < 0 || canvas >= SS_CANVAS_COUNT)
		return seen;
	struct reader *reader = &readers[canvas];
	if (os_atomic_load_long(&reader->frame_id) == seen)
		return seen;
	lock_reader(reader);
	long id = os_atomic_load_long(&reader->frame_id);
	size_t size = (size_t)reader->frame_width * reader->frame_height * 4;
	if (reader->frame && size && size <= capacity) {
		memcpy(out, reader->frame, size);
		*width = reader->frame_width;
		*height = reader->frame_height;
	} else {
		*width = reader->frame_width;
		*height = reader->frame_height;
		id = seen;
	}
	unlock_reader(reader);
	return id;
}
