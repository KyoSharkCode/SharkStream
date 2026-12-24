/* Stroke and glow: an outline and a light around a picture with a transparent
 * background (an avatar, an image, a page), as a filter of the engine.
 *
 * Written for SharkStream. How it is drawn, always on the graphics card:
 *
 * 1. The picture as it is, into a texture.
 * 2. For the stroke, how far each pixel is from the picture, by jump flooding:
 *    each pixel asks others further and further near which edge they have, so a
 *    wide stroke costs little more than a thin one and is as smooth and round.
 * 3. For the glow, the shape of the picture (with its stroke) is made smaller
 *    and blurred, first across and then down.
 * 4. Everything together: the glow below, the stroke over it, the picture on top.
 *
 * It is done once per frame, though the source shows on both canvases. The
 * picture keeps its size, so nothing can be drawn outside it. Sizes are for a
 * picture 1080 high: the same stroke if the avatar comes larger or smaller.
 *
 * Update, tick and render run on the graphics thread of the engine. */

#include <obs.h>
#include <graphics/vec2.h>
#include <graphics/vec4.h>
#include <util/bmem.h>

#include <math.h>

#define FILTER_ID "sharkstream_brillo"
#define FILTER_NAME "sharkstream-brillo"

/* The height the sizes are for. */
#define REFERENCE_HEIGHT 1080.0f
/* How far the blur reaches, in pixels of the reduced shape: as in PSBlur. */
#define BLUR_REACH 16.0f
/* The shape is reduced at most this many times, by half each time. */
#define REDUCTIONS 5

static const char *shaders =
	"uniform float4x4 ViewProj;\n"
	"uniform texture2d image;\n"
	"uniform texture2d distances;\n"
	"uniform texture2d light;\n"
	"uniform float2 texel;\n"
	"uniform float jump;\n"
	"uniform float stroke_size;\n"
	"uniform float4 stroke_color;\n"
	"uniform float4 glow_color;\n"
	"uniform float glow_strength;\n"
	"uniform float2 direction;\n"
	"uniform float falloff;\n"
	"\n"
	"sampler_state exact {\n"
	"	Filter   = Point;\n"
	"	AddressU = Clamp;\n"
	"	AddressV = Clamp;\n"
	"};\n"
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
	/* Where the nearest pixel of the picture is, from this one (xy), and what
	 * its soft edge adds to the distance (z). Far away: none known yet. */
	"float4 PSSeed(VertInOut vert_in) : TARGET\n"
	"{\n"
	"	float alpha = image.Sample(exact, vert_in.uv).a;\n"
	"	return (alpha >= 0.5) ? float4(0.0, 0.0, 1.0 - alpha, 1.0) : float4(9000.0, 9000.0, 0.0, 1.0);\n"
	"}\n"
	"\n"
	"float4 PSJump(VertInOut vert_in) : TARGET\n"
	"{\n"
	"	float4 best = float4(9000.0, 9000.0, 0.0, 1.0);\n"
	"	float nearest = 20000.0;\n"
	"	for (int y = -1; y <= 1; y++) {\n"
	"		for (int x = -1; x <= 1; x++) {\n"
	"			float2 away = float2(x, y) * jump;\n"
	"			float2 uv = vert_in.uv + away * texel;\n"
	"			float4 found = distances.Sample(exact, uv);\n"
	"			found.xy += away;\n"
	"			float total = length(found.xy) + found.z;\n"
	"			bool inside = uv.x >= 0.0 && uv.x <= 1.0 && uv.y >= 0.0 && uv.y <= 1.0;\n"
	"			if (inside && total < nearest) {\n"
	"				nearest = total;\n"
	"				best = found;\n"
	"			}\n"
	"		}\n"
	"	}\n"
	"	return best;\n"
	"}\n"
	"\n"
	"float stroke_at(float2 uv)\n"
	"{\n"
	"	float4 found = distances.Sample(exact, uv);\n"
	"	return saturate(stroke_size + 0.5 - length(found.xy) - found.z);\n"
	"}\n"
	"\n"
	"float4 PSShape(VertInOut vert_in) : TARGET\n"
	"{\n"
	"	return float4(image.Sample(smooth_one, vert_in.uv).a, 0.0, 0.0, 1.0);\n"
	"}\n"
	"\n"
	"float4 PSShapeWithStroke(VertInOut vert_in) : TARGET\n"
	"{\n"
	"	return float4(max(image.Sample(smooth_one, vert_in.uv).a, stroke_at(vert_in.uv)), 0.0, 0.0, 1.0);\n"
	"}\n"
	"\n"
	"float4 PSReduce(VertInOut vert_in) : TARGET\n"
	"{\n"
	"	return float4(image.Sample(smooth_one, vert_in.uv).r, 0.0, 0.0, 1.0);\n"
	"}\n"
	"\n"
	"float4 PSBlur(VertInOut vert_in) : TARGET\n"
	"{\n"
	"	float total = 0.0;\n"
	"	float weights = 0.0;\n"
	"	for (int i = -16; i <= 16; i++) {\n"
	"		float weight = exp(-falloff * float(i * i));\n"
	"		total += image.Sample(smooth_one, vert_in.uv + direction * float(i)).r * weight;\n"
	"		weights += weight;\n"
	"	}\n"
	"	return float4(total / weights, 0.0, 0.0, 1.0);\n"
	"}\n"
	"\n"
	/* Colours are already multiplied by their opacity. */
	"float4 below(float4 top, float3 color, float opacity)\n"
	"{\n"
	"	return top + float4(color * opacity, opacity) * (1.0 - top.a);\n"
	"}\n"
	"\n"
	"float4 PSStroke(VertInOut vert_in) : TARGET\n"
	"{\n"
	"	return below(image.Sample(exact, vert_in.uv), stroke_color.rgb, stroke_at(vert_in.uv));\n"
	"}\n"
	"\n"
	"float glow_at(float2 uv)\n"
	"{\n"
	"	return saturate(light.Sample(smooth_one, uv).r * glow_strength);\n"
	"}\n"
	"\n"
	"float4 PSGlow(VertInOut vert_in) : TARGET\n"
	"{\n"
	"	return below(image.Sample(exact, vert_in.uv), glow_color.rgb, glow_at(vert_in.uv));\n"
	"}\n"
	"\n"
	"float4 PSBoth(VertInOut vert_in) : TARGET\n"
	"{\n"
	"	float4 color = below(image.Sample(exact, vert_in.uv), stroke_color.rgb, stroke_at(vert_in.uv));\n"
	"	return below(color, glow_color.rgb, glow_at(vert_in.uv));\n"
	"}\n"
	"\n"
#define TECHNIQUE(name, shader)                                                                               \
	"technique " name "\n{\n	pass\n	{\n		vertex_shader = VSDefault(vert_in);\n"          \
	"		pixel_shader  = " shader "(vert_in);\n	}\n}\n\n"
	TECHNIQUE("Seed", "PSSeed")
	TECHNIQUE("Jump", "PSJump")
	TECHNIQUE("Shape", "PSShape")
	TECHNIQUE("ShapeWithStroke", "PSShapeWithStroke")
	TECHNIQUE("Reduce", "PSReduce")
	TECHNIQUE("Blur", "PSBlur")
	TECHNIQUE("Stroke", "PSStroke")
	TECHNIQUE("Glow", "PSGlow")
	TECHNIQUE("Both", "PSBoth");

/* The shaders, for all the filters: made when the engine starts, so turning a
 * stroke on during a stream does not hold it back. */
static gs_effect_t *effect;

struct brillo {
	obs_source_t *context;

	bool stroke;
	float stroke_size;
	struct vec4 stroke_color;
	bool glow;
	float glow_size;
	float glow_strength;
	struct vec4 glow_color;

	gs_texrender_t *picture;
	/* The jumps go from one to the other. */
	gs_texrender_t *distances[2];
	int last;
	/* The shape, smaller each time, and the two of the blur. */
	gs_texrender_t *shapes[REDUCTIONS];
	gs_texrender_t *blurred[2];

	/* What the pass about to be drawn needs besides (see give_values). */
	float jump;
	struct vec2 direction;
	float falloff;

	/* What is in the textures is of this frame, and of this size. */
	bool ready;
	uint32_t width;
	uint32_t height;
};

static const char *brillo_get_name(void *type_data)
{
	(void)type_data;
	return "Stroke and glow";
}

static void color_from(struct vec4 *color, long long value)
{
	vec4_set(color, (float)(value & 0xFF) / 255.0f, (float)((value >> 8) & 0xFF) / 255.0f,
		 (float)((value >> 16) & 0xFF) / 255.0f, 1.0f);
}

static void brillo_update(void *data, obs_data_t *settings)
{
	struct brillo *brillo = data;
	brillo->stroke_size = (float)obs_data_get_double(settings, "stroke_size");
	brillo->stroke = obs_data_get_bool(settings, "stroke") && brillo->stroke_size > 0.0f;
	color_from(&brillo->stroke_color, obs_data_get_int(settings, "stroke_color"));
	brillo->glow_size = (float)obs_data_get_double(settings, "glow_size");
	brillo->glow_strength = (float)obs_data_get_double(settings, "glow_strength");
	brillo->glow = obs_data_get_bool(settings, "glow") && brillo->glow_size > 0.0f &&
		       brillo->glow_strength > 0.0f;
	color_from(&brillo->glow_color, obs_data_get_int(settings, "glow_color"));
	brillo->ready = false;
}

static void *brillo_create(obs_data_t *settings, obs_source_t *context)
{
	struct brillo *brillo = bzalloc(sizeof(*brillo));
	brillo->context = context;

	obs_enter_graphics();
	brillo->picture = gs_texrender_create(GS_RGBA, GS_ZS_NONE);
	for (int i = 0; i < 2; i++) {
		brillo->distances[i] = gs_texrender_create(GS_RGBA16F, GS_ZS_NONE);
		brillo->blurred[i] = gs_texrender_create(GS_R16F, GS_ZS_NONE);
	}
	for (int i = 0; i < REDUCTIONS; i++)
		brillo->shapes[i] = gs_texrender_create(GS_R16F, GS_ZS_NONE);
	obs_leave_graphics();

	brillo_update(brillo, settings);
	return brillo;
}

static void brillo_destroy(void *data)
{
	struct brillo *brillo = data;
	obs_enter_graphics();
	gs_texrender_destroy(brillo->picture);
	for (int i = 0; i < 2; i++) {
		gs_texrender_destroy(brillo->distances[i]);
		gs_texrender_destroy(brillo->blurred[i]);
	}
	for (int i = 0; i < REDUCTIONS; i++)
		gs_texrender_destroy(brillo->shapes[i]);
	obs_leave_graphics();
	bfree(brillo);
}

static void brillo_tick(void *data, float seconds)
{
	struct brillo *brillo = data;
	(void)seconds;
	brillo->ready = false;
}

static gs_eparam_t *param(const char *name)
{
	return gs_effect_get_param_by_name(effect, name);
}

/* Starts drawing into `target`, empty. */
static bool begin(gs_texrender_t *target, uint32_t width, uint32_t height)
{
	gs_texrender_reset(target);
	if (!gs_texrender_begin_with_color_space(target, width, height, GS_CS_SRGB))
		return false;
	struct vec4 nothing;
	vec4_zero(&nothing);
	gs_clear(GS_CLEAR_COLOR, &nothing, 0.0f, 0);
	gs_ortho(0.0f, (float)width, 0.0f, (float)height, -100.0f, 100.0f);
	return true;
}

/* Everything the shaders may read. All of it before each pass: the engine
 * forgets the values when a pass ends, and does not draw if one is missing. */
static void give_values(struct brillo *brillo, gs_texture_t *image)
{
	struct vec2 texel;
	vec2_set(&texel, 1.0f / (float)brillo->width, 1.0f / (float)brillo->height);
	gs_effect_set_texture(param("image"), image);
	if (brillo->stroke)
		gs_effect_set_texture(param("distances"), gs_texrender_get_texture(brillo->distances[brillo->last]));
	if (brillo->glow)
		gs_effect_set_texture(param("light"), gs_texrender_get_texture(brillo->blurred[1]));
	gs_effect_set_vec2(param("texel"), &texel);
	gs_effect_set_float(param("jump"), brillo->jump);
	gs_effect_set_float(param("stroke_size"), brillo->stroke_size * (float)brillo->height / REFERENCE_HEIGHT);
	gs_effect_set_vec4(param("stroke_color"), &brillo->stroke_color);
	gs_effect_set_vec4(param("glow_color"), &brillo->glow_color);
	gs_effect_set_float(param("glow_strength"), brillo->glow_strength);
	gs_effect_set_vec2(param("direction"), &brillo->direction);
	gs_effect_set_float(param("falloff"), brillo->falloff);
}

/* Draws `image` into the whole of `target` with one of the shaders. */
static void pass(struct brillo *brillo, const char *shader, gs_texture_t *image, gs_texrender_t *target,
		 uint32_t width, uint32_t height)
{
	if (!begin(target, width, height))
		return;
	give_values(brillo, image);
	while (gs_effect_loop(effect, shader))
		gs_draw_sprite(NULL, 0, width, height);
	gs_texrender_end(target);
}

/* The picture without this filter, into a texture. */
static bool draw_picture(struct brillo *brillo, obs_source_t *target)
{
	obs_source_t *parent = obs_filter_get_parent(brillo->context);
	if (!begin(brillo->picture, brillo->width, brillo->height))
		return false;
	gs_blend_state_push();
	gs_blend_function_separate(GS_BLEND_SRCALPHA, GS_BLEND_INVSRCALPHA, GS_BLEND_ONE, GS_BLEND_INVSRCALPHA);
	uint32_t flags = obs_source_get_output_flags(target);
	if (target == parent && !(flags & (OBS_SOURCE_CUSTOM_DRAW | OBS_SOURCE_ASYNC)))
		obs_source_default_render(target);
	else
		obs_source_video_render(target);
	gs_blend_state_pop();
	gs_texrender_end(brillo->picture);
	return true;
}

static void find_distances(struct brillo *brillo, gs_texture_t *picture, float size)
{
	uint32_t width = brillo->width, height = brillo->height;
	pass(brillo, "Seed", picture, brillo->distances[0], width, height);
	brillo->last = 0;
	/* The jumps halve each time: together they reach a little further than
	 * the stroke. One more of a pixel tidies up. */
	int jump = 1;
	while ((float)(2 * jump - 1) < size + 2.0f)
		jump *= 2;
	bool again = true;
	while (jump >= 1) {
		brillo->jump = (float)jump;
		pass(brillo, "Jump", picture, brillo->distances[1 - brillo->last], width, height);
		brillo->last = 1 - brillo->last;
		if (jump == 1 && again)
			again = false;
		else
			jump /= 2;
	}
}

static uint32_t half(uint32_t side)
{
	return side > 1 ? (side + 1) / 2 : 1;
}

static void make_light(struct brillo *brillo, gs_texture_t *picture, float size)
{
	uint32_t width = half(brillo->width), height = half(brillo->height);
	pass(brillo, brillo->stroke ? "ShapeWithStroke" : "Shape", picture, brillo->shapes[0], width, height);
	int used = 0;
	size /= 2.0f;
	while (size > BLUR_REACH && used + 1 < REDUCTIONS) {
		width = half(width);
		height = half(height);
		pass(brillo, "Reduce", gs_texrender_get_texture(brillo->shapes[used]), brillo->shapes[used + 1], width,
		     height);
		used++;
		size /= 2.0f;
	}
	if (size > BLUR_REACH)
		size = BLUR_REACH;

	/* The size is where the light is gone: about two and a half deviations. */
	float deviation = fmaxf(size / 2.5f, 0.3f);
	brillo->falloff = 1.0f / (2.0f * deviation * deviation);
	vec2_set(&brillo->direction, 1.0f / (float)width, 0.0f);
	pass(brillo, "Blur", gs_texrender_get_texture(brillo->shapes[used]), brillo->blurred[0], width, height);
	vec2_set(&brillo->direction, 0.0f, 1.0f / (float)height);
	pass(brillo, "Blur", gs_texrender_get_texture(brillo->blurred[0]), brillo->blurred[1], width, height);
}

static void brillo_render(void *data, gs_effect_t *unused)
{
	struct brillo *brillo = data;
	(void)unused;
	obs_source_t *target = obs_filter_get_target(brillo->context);
	uint32_t width = target ? obs_source_get_base_width(target) : 0;
	uint32_t height = target ? obs_source_get_base_height(target) : 0;
	if (!effect || !width || !height || (!brillo->stroke && !brillo->glow)) {
		obs_source_skip_video_filter(brillo->context);
		return;
	}

	float scale = (float)height / REFERENCE_HEIGHT;
	if (!brillo->ready || brillo->width != width || brillo->height != height) {
		brillo->ready = false;
		brillo->width = width;
		brillo->height = height;
		if (!draw_picture(brillo, target)) {
			obs_source_skip_video_filter(brillo->context);
			return;
		}
		gs_texture_t *picture = gs_texrender_get_texture(brillo->picture);
		const bool srgb = gs_framebuffer_srgb_enabled();
		gs_enable_framebuffer_srgb(false);
		gs_blend_state_push();
		gs_enable_blending(false);
		if (brillo->stroke)
			find_distances(brillo, picture, brillo->stroke_size * scale);
		if (brillo->glow)
			make_light(brillo, picture, brillo->glow_size * scale);
		gs_blend_state_pop();
		gs_enable_framebuffer_srgb(srgb);
		brillo->ready = true;
	}

	const bool srgb = gs_framebuffer_srgb_enabled();
	gs_enable_framebuffer_srgb(false);
	gs_blend_state_push();
	gs_blend_function(GS_BLEND_ONE, GS_BLEND_INVSRCALPHA);

	give_values(brillo, gs_texrender_get_texture(brillo->picture));
	const char *shader = !brillo->glow ? "Stroke" : brillo->stroke ? "Both" : "Glow";
	while (gs_effect_loop(effect, shader))
		gs_draw_sprite(NULL, 0, width, height);

	gs_blend_state_pop();
	gs_enable_framebuffer_srgb(srgb);
}

static struct obs_source_info brillo_info = {
	.id = FILTER_ID,
	.type = OBS_SOURCE_TYPE_FILTER,
	.output_flags = OBS_SOURCE_VIDEO,
	.get_name = brillo_get_name,
	.create = brillo_create,
	.destroy = brillo_destroy,
	.update = brillo_update,
	.video_tick = brillo_tick,
	.video_render = brillo_render,
};

/* Makes the filter known to the engine and its shaders (once, after it
 * started). */
void ss_brillo_register(void)
{
	char *error = NULL;
	obs_enter_graphics();
	effect = gs_effect_create(shaders, "sharkstream-brillo.effect", &error);
	obs_leave_graphics();
	if (!effect)
		blog(LOG_ERROR, "[brillo] the shaders could not be made: %s", error ? error : "?");
	bfree(error);
	obs_register_source(&brillo_info);
}

/* Before the engine stops, once no scene is left. */
void ss_brillo_release(void)
{
	obs_enter_graphics();
	gs_effect_destroy(effect);
	effect = NULL;
	obs_leave_graphics();
}

/* The stroke and the glow of a source, as JSON (see brillo_update). NULL:
 * neither, and nothing left to draw. */
bool ss_source_brillo(void *source, const char *settings_json)
{
	obs_source_t *filter = obs_source_get_filter_by_name(source, FILTER_NAME);
	if (!settings_json) {
		if (filter)
			obs_source_filter_remove(source, filter);
		obs_source_release(filter);
		return true;
	}
	obs_data_t *settings = obs_data_create_from_json(settings_json);
	bool done = settings != NULL;
	if (settings && filter) {
		obs_source_update(filter, settings);
	} else if (settings) {
		filter = obs_source_create_private(FILTER_ID, FILTER_NAME, settings);
		if (filter)
			obs_source_filter_add(source, filter);
		else
			done = false;
	}
	obs_data_release(settings);
	obs_source_release(filter);
	return done;
}
