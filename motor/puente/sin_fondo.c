/* Recording without background: one source alone (an avatar), with its
 * transparency, into a .mov (see mov.c), at the size asked for and apart from the
 * canvases, the recording and the stream.
 *
 * Written for SharkStream. The engine draws one more picture each frame, only for
 * this, in a view of its own, where a source of ours (the painter) draws:
 *
 * 1. The source with its stroke and its glow, over nothing. Drawn that way its
 *    colours are multiplied by its opacity.
 * 2. That picture at the size of the video, with the colours divided by the
 *    opacity again: what the editors expect. Without this the edges are dark.
 *
 * An output of ours receives the pictures and the sound (the mix of the
 * recordings) and gives them to mov.c. All of the file happens on the thread of
 * the view, which brings the pictures: neither the window, nor the sound of the
 * stream, wait for the disk. */

#include <obs.h>
#include <graphics/vec4.h>
#include <util/bmem.h>
#include <util/darray.h>
#include <util/platform.h>
#include <util/threading.h>

#include <stdio.h>
#include <string.h>

#include "mov.h"

/* The recording of a canvas (puente.c): forget when the last one began, and when
 * the one there is did. */
void ss_recording_expect(void);
uint64_t ss_recording_began(void);

#define PAINTER_ID "sharkstream_sin_fondo_imagen"
#define OUTPUT_ID "sharkstream_sin_fondo"
#define SAMPLE_RATE 48000
#define SOUND_BYTES 4 /* Stereo, 16 bits. */
/* The longest the end of the sound is waited for. */
#define SOUND_WAIT_NS 2000000000ULL

static const char *shaders =
	"uniform float4x4 ViewProj;\n"
	"uniform texture2d image;\n"
	"\n"
	"sampler_state smooth_one {\n"
	"	Filter   = Linear;\n"
	"	AddressU = Clamp;\n"
	"	AddressV = Clamp;\n"
	"};\n"
	"\n"
	"struct VertInOut {\n"
	"	float4 pos : POSITION;\n"
	"	float2 uv  : TEXCOORD0;\n"
	"};\n"
	"\n"
	"VertInOut VSDefault(VertInOut vert_in)\n"
	"{\n"
	"	VertInOut vert_out;\n"
	"	vert_out.pos = mul(float4(vert_in.pos.xyz, 1.0), ViewProj);\n"
	"	vert_out.uv  = vert_in.uv;\n"
	"	return vert_out;\n"
	"}\n"
	"\n"
	"float4 PSApart(VertInOut vert_in) : TARGET\n"
	"{\n"
	"	float4 color = image.Sample(smooth_one, vert_in.uv);\n"
	"	if (color.a <= 0.0)\n"
	"		return float4(0.0, 0.0, 0.0, 0.0);\n"
	"	return float4(saturate(color.rgb / color.a), color.a);\n"
	"}\n"
	"\n"
	"technique Apart\n"
	"{\n"
	"	pass\n"
	"	{\n"
	"		vertex_shader = VSDefault(vert_in);\n"
	"		pixel_shader  = PSApart(vert_in);\n"
	"	}\n"
	"}\n";

static gs_effect_t *effect;

/* The recording there is, if any. */
static struct {
	obs_source_t *source;
	obs_source_t *painter;
	obs_view_t *view;
	video_t *video;
	obs_output_t *output;
	uint32_t width;
	uint32_t height;
	/* One picture out of this many of the engine. */
	uint32_t divisor;
	uint32_t fps_num;
	uint32_t fps_den;

	/* Asked to end; and the file is closed, with this code (OBS_OUTPUT_…). */
	volatile bool stopping;
	volatile bool finished;

	/* It has to begin with the same picture as the recording of a canvas that
	 * starts right after it. When that one is known, the pictures before it are
	 * left out: until then they are kept in memory. */
	bool following;

	/* The pictures in the video so far, and those of them that are the one
	 * before again, because the computer was late. */
	volatile long pictures;
	volatile long repeated;

	/* The sound that came and is not in the file yet, guarded by `lock` (a
	 * spin lock: the copies are short), and when its first sample was (0:
	 * nothing came). */
	volatile long lock;
	struct darray sound;
	uint64_t sound_at;

	/* Only the thread of the pictures. */
	struct ss_mov *mov;
	uint32_t ticks;
	const uint8_t *last;
	/* The sound that waits to be written, how much of it is from before the
	 * first picture, and how much was written. */
	struct darray waiting;
	bool sound_placed;
	uint64_t sound_extra;
	uint64_t sound_written;
	/* When the video began, in the clock of the engine. */
	uint64_t started_at;
	/* When it was noticed that it has to end (0: not yet). */
	uint64_t stopped_at;
} now;

/* How the last one ended. */
static volatile long last_code;
static char last_error[256];

static void lock_sound(void)
{
	while (!os_atomic_compare_swap_long(&now.lock, 0, 1))
		;
}

static void unlock_sound(void)
{
	os_atomic_set_long(&now.lock, 0);
}

/* ---- The painter ---- */

struct painter {
	gs_texrender_t *picture;
};

static const char *painter_get_name(void *type_data)
{
	(void)type_data;
	return "Without background";
}

static void *painter_create(obs_data_t *settings, obs_source_t *source)
{
	(void)settings;
	(void)source;
	struct painter *painter = bzalloc(sizeof(*painter));
	obs_enter_graphics();
	painter->picture = gs_texrender_create(GS_RGBA, GS_ZS_NONE);
	obs_leave_graphics();
	return painter;
}

static void painter_destroy(void *data)
{
	struct painter *painter = data;
	obs_enter_graphics();
	gs_texrender_destroy(painter->picture);
	obs_leave_graphics();
	bfree(painter);
}

static uint32_t painter_width(void *data)
{
	(void)data;
	return now.width;
}

static uint32_t painter_height(void *data)
{
	(void)data;
	return now.height;
}

/* Draws `source` alone where the engine is drawing, a picture of `full_width` x
 * `full_height`, as explained at the top; `picture` is for the first step. False
 * if the source has no picture. */
static bool paint(gs_texrender_t *picture, obs_source_t *source, uint32_t full_width, uint32_t full_height)
{
	uint32_t width = obs_source_get_width(source);
	uint32_t height = obs_source_get_height(source);
	if (!effect || !width || !height)
		return false;

	gs_texrender_reset(picture);
	if (!gs_texrender_begin_with_color_space(picture, width, height, GS_CS_SRGB))
		return false;
	struct vec4 nothing;
	vec4_zero(&nothing);
	gs_clear(GS_CLEAR_COLOR, &nothing, 0.0f, 0);
	gs_ortho(0.0f, (float)width, 0.0f, (float)height, -100.0f, 100.0f);
	gs_blend_state_push();
	gs_blend_function_separate(GS_BLEND_SRCALPHA, GS_BLEND_INVSRCALPHA, GS_BLEND_ONE, GS_BLEND_INVSRCALPHA);
	/* The sources this is offered for (Kind::takes_effects) leave here the values
	 * as they are stored, multiplied by the opacity: dividing undoes it. */
	obs_source_video_render(source);
	gs_blend_state_pop();
	gs_texrender_end(picture);

	/* As large as it fits, in the middle: the picture may change its shape. */
	float scale = (float)full_width / (float)width;
	if (scale * (float)height > (float)full_height)
		scale = (float)full_height / (float)height;
	float drawn_width = (float)width * scale, drawn_height = (float)height * scale;

	const bool srgb = gs_framebuffer_srgb_enabled();
	gs_enable_framebuffer_srgb(false);
	gs_blend_state_push();
	gs_enable_blending(false);
	gs_matrix_push();
	gs_matrix_translate3f(((float)full_width - drawn_width) / 2.0f, ((float)full_height - drawn_height) / 2.0f, 0.0f);
	gs_matrix_scale3f(scale, scale, 1.0f);
	gs_effect_set_texture(gs_effect_get_param_by_name(effect, "image"), gs_texrender_get_texture(picture));
	while (gs_effect_loop(effect, "Apart"))
		gs_draw_sprite(NULL, 0, width, height);
	gs_matrix_pop();
	gs_blend_state_pop();
	gs_enable_framebuffer_srgb(srgb);
	return true;
}

static void painter_render(void *data, gs_effect_t *unused)
{
	struct painter *painter = data;
	(void)unused;
	paint(painter->picture, now.source, now.width, now.height);
}

static struct obs_source_info painter_info = {
	.id = PAINTER_ID,
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_VIDEO | OBS_SOURCE_CUSTOM_DRAW | OBS_SOURCE_CAP_DISABLED,
	.get_name = painter_get_name,
	.create = painter_create,
	.destroy = painter_destroy,
	.video_render = painter_render,
	.get_width = painter_width,
	.get_height = painter_height,
};

/* ---- The output ---- */

/* How many samples last as long as the pictures so far. */
static uint64_t sound_length(void)
{
	return (uint64_t)now.pictures * now.divisor * SAMPLE_RATE * now.fps_den / now.fps_num;
}

/* Writes the sound that came, only as far as the pictures go: it arrives before
 * them, and what is ahead waits for its turn (or is left out at the end). */
static void write_sound(void)
{
	lock_sound();
	uint64_t at = now.sound_at;
	darray_push_back_array(1, &now.waiting, now.sound.array, now.sound.num);
	now.sound.num = 0;
	unlock_sound();
	if (!now.waiting.num)
		return;

	if (!now.sound_placed) {
		/* The first one is a little before or after the first picture: what is
		 * missing is silence and what is left over is not kept. */
		now.sound_placed = true;
		int64_t ahead = ((int64_t)at - (int64_t)now.started_at) * SAMPLE_RATE / 1000000000LL;
		if (ahead < 0) {
			now.sound_extra = (uint64_t)-ahead;
		} else if (ahead > 0 && ahead < SAMPLE_RATE * 10) {
			uint8_t *silence = bzalloc((size_t)ahead * SOUND_BYTES);
			darray_insert_array(1, &now.waiting, 0, silence, (size_t)ahead * SOUND_BYTES);
			bfree(silence);
		}
	}

	uint64_t count = now.waiting.num / SOUND_BYTES;
	uint64_t used = now.sound_extra < count ? now.sound_extra : count;
	now.sound_extra -= used;
	uint64_t length = sound_length();
	uint64_t room = length > now.sound_written ? length - now.sound_written : 0;
	uint64_t given = count - used < room ? count - used : room;
	if (given) {
		ss_mov_sound(now.mov, (const uint8_t *)now.waiting.array + used * SOUND_BYTES, (uint32_t)given);
		now.sound_written += given;
	}
	if (used + given)
		darray_erase_range(1, &now.waiting, 0, (size_t)(used + given) * SOUND_BYTES);
}

/* Looks whether the recording it follows has begun, to begin with its first
 * picture. With `now_or_never`, it stops waiting. */
static void follow_recording(bool now_or_never)
{
	if (!now.following)
		return;
	uint64_t began = ss_recording_began();
	/* Much longer than any encoder takes to give its first picture. */
	if (!began && !now_or_never && now.pictures < (long)(3 * now.fps_num / now.fps_den / now.divisor))
		return;
	now.following = false;
	const uint64_t each = 1000000000ULL * now.fps_den * now.divisor / now.fps_num;
	uint64_t skip = 0;
	/* To the nearest one: the times are not exact multiples. */
	if (now.started_at && began > now.started_at)
		skip = (began - now.started_at + each / 2) / each;
	if (skip >= (uint64_t)now.pictures)
		skip = 0;
	ss_mov_begin(now.mov, skip);
	now.started_at += skip * each;
	now.pictures -= (long)skip;
	blog(LOG_INFO, "[sin fondo] %llu pictures left out, %.1f ms from the recording", (unsigned long long)skip,
	     began ? ((double)now.started_at - (double)began) / 1000000.0 : 0.0);
}

/* Closes the file and keeps how it went. */
static void finish(void)
{
	struct ss_mov *mov = now.mov;
	if (mov) {
		follow_recording(true);
		if (now.started_at)
			write_sound();
		now.mov = NULL;
		int error = ss_mov_close(mov);
		if (error) {
			ss_mov_error_text(error, last_error, sizeof(last_error));
			os_atomic_set_long(&last_code, ss_mov_error_is_space(error) ? OBS_OUTPUT_NO_SPACE
										   : OBS_OUTPUT_ERROR);
		}
	}
	os_atomic_set_bool(&now.finished, true);
}

static const char *output_get_name(void *type_data)
{
	(void)type_data;
	return "Without background";
}

static void *output_create(obs_data_t *settings, obs_output_t *output)
{
	(void)settings;
	return output;
}

static void output_destroy(void *data)
{
	(void)data;
}

static bool output_start(void *data)
{
	obs_output_t *output = data;
	if (!obs_output_can_begin_data_capture(output, 0))
		return false;
	struct audio_convert_info sound = {
		.samples_per_sec = SAMPLE_RATE,
		.format = AUDIO_FORMAT_16BIT,
		.speakers = SPEAKERS_STEREO,
	};
	obs_output_set_audio_conversion(output, &sound);
	return obs_output_begin_data_capture(output, 0);
}

static void output_stop(void *data, uint64_t ts)
{
	(void)ts;
	obs_output_end_data_capture(data);
}

/* Each picture of the view, on its thread. When the computer falls behind, the
 * engine gives the same one again. */
static void output_video(void *data, struct video_data *frame)
{
	(void)data;
	if (os_atomic_load_bool(&now.finished))
		return;
	if (os_atomic_load_bool(&now.stopping)) {
		/* The sound can come well after the pictures if the computer is busy:
		 * the file is closed once it is as long as they are. */
		if (!now.stopped_at)
			now.stopped_at = os_gettime_ns();
		follow_recording(true);
		if (now.pictures)
			write_sound();
		if (now.sound_written >= sound_length() || ss_mov_error(now.mov) ||
		    os_gettime_ns() - now.stopped_at > SOUND_WAIT_NS)
			finish();
		return;
	}
	if (now.ticks++ % now.divisor)
		return;
	if (!now.started_at)
		now.started_at = frame->timestamp;
	bool again = frame->data[0] == now.last;
	bool good = again ? ss_mov_repeat(now.mov) : ss_mov_picture(now.mov, frame->data[0], frame->linesize[0]);
	now.last = frame->data[0];
	os_atomic_inc_long(&now.pictures);
	if (again)
		os_atomic_inc_long(&now.repeated);
	follow_recording(false);
	if (!now.following)
		write_sound();
	if (!good || ss_mov_error(now.mov))
		finish();
}

static void output_audio(void *data, struct audio_data *frames)
{
	(void)data;
	if (os_atomic_load_bool(&now.finished))
		return;
	lock_sound();
	if (!now.sound_at)
		now.sound_at = frames->timestamp;
	darray_push_back_array(1, &now.sound, frames->data[0], (size_t)frames->frames * SOUND_BYTES);
	unlock_sound();
}

static struct obs_output_info output_info = {
	.id = OUTPUT_ID,
	.flags = OBS_OUTPUT_AV,
	.get_name = output_get_name,
	.create = output_create,
	.destroy = output_destroy,
	.start = output_start,
	.stop = output_stop,
	.raw_video = output_video,
	.raw_audio = output_audio,
};

/* ---- A photo ---- */

struct photo {
	obs_source_t *source;
	uint32_t width;
	uint32_t height;
	uint8_t *out;
	bool done;
};

/* On the graphics thread, between two pictures: where the sources are drawn. */
static void take_photo(void *param)
{
	struct photo *photo = param;
	const uint32_t width = photo->width, height = photo->height;
	obs_enter_graphics();
	gs_texrender_t *picture = gs_texrender_create(GS_RGBA, GS_ZS_NONE);
	gs_texrender_t *whole = gs_texrender_create(GS_RGBA, GS_ZS_NONE);
	gs_stagesurf_t *stage = gs_stagesurface_create(width, height, GS_RGBA);
	bool drawn = false;
	if (picture && whole && stage && gs_texrender_begin_with_color_space(whole, width, height, GS_CS_SRGB)) {
		struct vec4 nothing;
		vec4_zero(&nothing);
		gs_clear(GS_CLEAR_COLOR, &nothing, 0.0f, 0);
		gs_ortho(0.0f, (float)width, 0.0f, (float)height, -100.0f, 100.0f);
		drawn = paint(picture, photo->source, width, height);
		gs_texrender_end(whole);
	}
	uint8_t *data;
	uint32_t row;
	if (drawn) {
		gs_stage_texture(stage, gs_texrender_get_texture(whole));
		if (gs_stagesurface_map(stage, &data, &row)) {
			for (uint32_t y = 0; y < height; y++)
				memcpy(photo->out + (size_t)y * width * 4, data + (size_t)y * row, (size_t)width * 4);
			gs_stagesurface_unmap(stage);
			photo->done = true;
		}
	}
	gs_stagesurface_destroy(stage);
	gs_texrender_destroy(whole);
	gs_texrender_destroy(picture);
	obs_leave_graphics();
}

/* A picture of `source` alone, without background, of `width` x `height`: RGBA, 8
 * bits, with the colour not multiplied by the opacity, into `out` (`size` bytes).
 * Also while it is being recorded. */
bool ss_photo(void *source, uint32_t width, uint32_t height, uint8_t *out, size_t size)
{
	struct photo photo = {source, width, height, out, false};
	if (!effect || !source || size < (size_t)width * height * 4)
		return false;
	obs_queue_task(OBS_TASK_GRAPHICS, take_photo, &photo, true);
	return photo.done;
}

/* ---- For the application ---- */

/* Gives back everything of the recording; the file must be closed, or it is
 * closed here. */
static void release(void)
{
	if (now.output) {
		/* Waits until no more pictures or sound come. */
		obs_output_force_stop(now.output);
		obs_output_release(now.output);
	}
	if (now.mov)
		finish();
	if (now.pictures)
		blog(LOG_INFO, "[sin fondo] %ld of %ld pictures repeated because the computer was late", now.repeated,
		     now.pictures);
	if (now.view) {
		obs_view_set_source(now.view, 0, NULL);
		obs_view_remove(now.view);
		obs_view_destroy(now.view);
	}
	obs_source_release(now.painter);
	if (now.source) {
		obs_source_dec_active(now.source);
		obs_source_release(now.source);
	}
	darray_free(&now.sound);
	darray_free(&now.waiting);
	memset(&now, 0, sizeof(now));
}

/* Makes the painter and the output known to the engine (once, after it
 * started). */
void ss_transparent_register(void)
{
	char *error = NULL;
	obs_enter_graphics();
	effect = gs_effect_create(shaders, "sharkstream-sin-fondo.effect", &error);
	obs_leave_graphics();
	if (!effect)
		blog(LOG_ERROR, "[sin fondo] the shaders could not be made: %s", error ? error : "?");
	bfree(error);
	obs_register_source(&painter_info);
	obs_register_output(&output_info);
}

static bool start(void *source, const char *path, uint32_t width, uint32_t height, uint32_t divisor)
{
	struct obs_video_info video;
	if (!effect || !obs_get_video_info(&video))
		return false;
	video.base_width = video.output_width = width;
	video.base_height = video.output_height = height;
	/* The picture as it is, with its opacity. */
	video.output_format = VIDEO_FORMAT_BGRA;
	video.range = VIDEO_RANGE_FULL;
	video.gpu_conversion = false;

	now.width = width;
	now.height = height;
	now.divisor = divisor ? divisor : 1;
	now.fps_num = video.fps_num;
	now.fps_den = video.fps_den;
	now.source = obs_source_get_ref(source);
	if (!now.source)
		return false;
	/* It goes on although its scene is no longer shown. */
	obs_source_inc_active(now.source);
	now.painter = obs_source_create_private(PAINTER_ID, "Sin fondo", NULL);
	now.view = obs_view_create();
	if (!now.painter || !now.view)
		return false;
	obs_view_set_source(now.view, 0, now.painter);
	now.video = obs_view_add2(now.view, &video);
	now.output = obs_output_create(OUTPUT_ID, "Sin fondo", NULL, NULL);
	if (!now.video || !now.output)
		return false;
	obs_output_set_media(now.output, now.video, obs_get_audio());

	/* Most of the processor, and some left for the avatar and the game. */
	int threads = os_get_logical_cores() * 3 / 4;
	struct ss_mov_settings settings = {
		.width = (int)width,
		.height = (int)height,
		.fps_num = (int)video.fps_num,
		.fps_den = (int)(video.fps_den * now.divisor),
		.sample_rate = SAMPLE_RATE,
		.threads = threads < 2 ? 2 : threads > 12 ? 12 : threads,
	};
	int error = 0;
	now.mov = ss_mov_open(path, &settings, &error);
	if (!now.mov) {
		ss_mov_error_text(error, last_error, sizeof(last_error));
		blog(LOG_ERROR, "[sin fondo] the file could not be started: %s", last_error);
		return false;
	}
	if (now.following)
		ss_mov_hold(now.mov);
	blog(LOG_INFO, "[sin fondo] %u x %u, one of each %u pictures, %d threads", width, height, now.divisor,
	     settings.threads);
	return obs_output_start(now.output);
}

/* Starts recording `source` alone, without background, as a video of `width` x
 * `height`, in the folder `folder` (forward slashes, already created), with a
 * name that starts with `name`. `divisor`: 1, all the pictures of the engine; 2,
 * half of them. With `follow`, the recording of a canvas starts right after, and
 * both begin with the same picture. The path of the file is written to `path`. */
bool ss_transparent_start(void *source, const char *folder, const char *name, uint32_t width, uint32_t height,
			  uint32_t divisor, bool follow, char *path, size_t path_size)
{
	if (now.source)
		return false;
	now.following = follow;
	if (follow)
		ss_recording_expect();
	last_error[0] = '\0';
	os_atomic_set_long(&last_code, OBS_OUTPUT_SUCCESS);

	char *date = os_generate_formatted_filename("mov", true, "%CCYY-%MM-%DD %hh-%mm-%ss");
	snprintf(path, path_size, "%s/%s %s", folder, name, date);
	bfree(date);
	if (start(source, path, width, height, divisor))
		return true;
	release();
	/* If the file was created, nothing got to be recorded in it. */
	os_unlink(path);
	return false;
}

/* When its first picture was, in the clock of the engine (0: not yet). */
uint64_t ss_transparent_began(void)
{
	return now.started_at;
}

/* Asks it to end; it is over when ss_transparent_active says so. */
void ss_transparent_stop(void)
{
	os_atomic_set_bool(&now.stopping, true);
}

/* Whether it is running, or still closing its file. Asked often by the
 * application: it also gives everything back when it ended. */
bool ss_transparent_active(void)
{
	if (!now.source)
		return false;
	if (!os_atomic_load_bool(&now.finished))
		return true;
	release();
	return false;
}

/* The pictures the computer could not record in time so far, and all of them. */
void ss_transparent_stats(uint32_t *late, uint32_t *total)
{
	*late = (uint32_t)os_atomic_load_long(&now.repeated);
	*total = (uint32_t)os_atomic_load_long(&now.pictures);
}

/* How the last one ended (OBS_OUTPUT_…) and the reason, in English, if any. */
int ss_transparent_result(const char **error)
{
	*error = last_error[0] ? last_error : NULL;
	return (int)os_atomic_load_long(&last_code);
}

/* Before the engine stops: what is being recorded is finished first. */
void ss_transparent_release(void)
{
	if (now.source) {
		ss_transparent_stop();
		for (int i = 0; i < 1000 && !os_atomic_load_bool(&now.finished); i++)
			os_sleep_ms(10);
		release();
	}
}

/* Once no source is left. */
void ss_transparent_unregister(void)
{
	obs_enter_graphics();
	gs_effect_destroy(effect);
	effect = NULL;
	obs_leave_graphics();
}
