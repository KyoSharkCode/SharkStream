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

/* Puts the first monitor of the system on the canvas, scaled to fit. */
int ss_show_screen(void)
{
	if (scene)
		return SS_OK;

	screen = obs_source_create("monitor_capture", "Pantalla", NULL, NULL);
	if (!screen)
		return SS_SCREEN_NO_SOURCE;

	/* The monitors are the options of the "monitor_id" property of the source. */
	bool found = false;
	obs_properties_t *properties = obs_source_properties(screen);
	obs_property_t *monitors = properties ? obs_properties_get(properties, "monitor_id") : NULL;
	if (monitors) {
		size_t count = obs_property_list_item_count(monitors);
		for (size_t i = 0; i < count && !found; i++) {
			const char *id = obs_property_list_item_string(monitors, i);
			if (!id || obs_property_list_item_disabled(monitors, i))
				continue;

			obs_data_t *settings = obs_data_create();
			obs_data_set_string(settings, "monitor_id", id);
			obs_source_update(screen, settings);
			obs_data_release(settings);
			found = true;
		}
	}
	if (properties)
		obs_properties_destroy(properties);

	if (!found) {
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

void ss_engine_stop(void)
{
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
