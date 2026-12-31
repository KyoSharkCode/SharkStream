/* Spout2: a source of SharkStream that shows what an avatar application (or
 * any other Spout2 sender) shares, without capturing its window.
 *
 * Written for SharkStream from the description of how Spout2 senders announce
 * themselves on Windows:
 *
 * - The shared memory "SpoutSenderNames" holds the names of the senders, each
 *   in a slot of 256 bytes, ended in zero; the first empty slot ends the list.
 * - The shared memory "ActiveSenderName" holds the name of the sender chosen
 *   as the active one.
 * - Each sender has a shared memory with its own name holding the description
 *   of its picture: a Direct3D 11 shared texture handle (32 bits), its width,
 *   its height and its format (then fields this source does not need).
 *
 * The picture is a texture on the graphics card, opened here on the device of
 * the engine (gs_texture_open_shared): nothing goes through the processor.
 *
 * Everything of the source (update, tick, render) runs on the graphics thread
 * of the engine, so it needs no locks. */

#include <obs.h>
#include <util/bmem.h>
#include <util/platform.h>

#include <stdio.h>
#include <string.h>

#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#endif

#define SPOUT_NAME_SIZE 256
#define SPOUT_NAMES "SpoutSenderNames"
#define SPOUT_ACTIVE "ActiveSenderName"
/* At most this many names are read from the list. */
#define SPOUT_MAX_SENDERS 64
/* How often the sender is looked at again, in nanoseconds. */
#define SPOUT_CHECK_NS 250000000ULL
/* When the shared picture cannot be opened, it is tried again after this long,
 * and twice as long each time up to the longest wait. */
#define SPOUT_RETRY_NS 500000000ULL
#define SPOUT_RETRY_MAX_NS 32000000000ULL

/* The start of the description of a sender, as it is in its shared memory. */
struct spout_info {
	uint32_t handle;
	uint32_t width;
	uint32_t height;
	uint32_t format;
	uint32_t usage;
};

struct spout_source {
	obs_source_t *source;
	/* The sender chosen; empty: the active one. */
	char sender[SPOUT_NAME_SIZE];
	/* What was last read of the sender, and the texture opened from it. */
	uint32_t handle;
	uint32_t width;
	uint32_t height;
	gs_texture_t *texture;
	bool reopen;
	uint64_t last_check;
	/* After failing to open the texture: when to try again, and the wait. */
	uint64_t retry_at;
	uint64_t retry_wait;
	bool warned;
};

#ifdef _WIN32
/* Copies `size` bytes of the shared memory `name` into `out`. */
static bool read_shared(const char *name, void *out, size_t size)
{
	HANDLE mapping = OpenFileMappingA(FILE_MAP_READ, FALSE, name);
	if (!mapping)
		return false;
	bool done = false;
	void *view = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, size);
	if (view) {
		memcpy(out, view, size);
		UnmapViewOfFile(view);
		done = true;
	}
	CloseHandle(mapping);
	return done;
}

/* Calls `fn` with each sender announced, until it returns false. */
static void each_sender(bool (*fn)(void *param, const char *name), void *param)
{
	HANDLE mapping = OpenFileMappingA(FILE_MAP_READ, FALSE, SPOUT_NAMES);
	if (!mapping)
		return;
	const char *names = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0);
	if (names) {
		MEMORY_BASIC_INFORMATION region;
		size_t size = VirtualQuery(names, &region, sizeof(region)) ? region.RegionSize : 0;
		size_t slots = size / SPOUT_NAME_SIZE;
		if (slots > SPOUT_MAX_SENDERS)
			slots = SPOUT_MAX_SENDERS;
		for (size_t i = 0; i < slots; i++) {
			char name[SPOUT_NAME_SIZE];
			memcpy(name, names + i * SPOUT_NAME_SIZE, SPOUT_NAME_SIZE);
			name[SPOUT_NAME_SIZE - 1] = '\0';
			if (!name[0] || !fn(param, name))
				break;
		}
		UnmapViewOfFile(names);
	}
	CloseHandle(mapping);
}
#endif

/* The name of the sender to show: the chosen one, else the active one. */
static bool current_sender(const struct spout_source *spout, char name[SPOUT_NAME_SIZE])
{
	if (spout->sender[0]) {
		snprintf(name, SPOUT_NAME_SIZE, "%s", spout->sender);
		return true;
	}
#ifdef _WIN32
	if (read_shared(SPOUT_ACTIVE, name, SPOUT_NAME_SIZE)) {
		name[SPOUT_NAME_SIZE - 1] = '\0';
		return name[0] != '\0';
	}
#endif
	return false;
}

static const char *spout_get_name(void *type_data)
{
	(void)type_data;
	return "Spout2";
}

static void spout_update(void *data, obs_data_t *settings)
{
	struct spout_source *spout = data;
	snprintf(spout->sender, sizeof(spout->sender), "%s", obs_data_get_string(settings, "sender"));
	/* Looked at again on the next tick. */
	spout->last_check = 0;
	spout->warned = false;
}

static void *spout_create(obs_data_t *settings, obs_source_t *source)
{
	struct spout_source *spout = bzalloc(sizeof(*spout));
	spout->source = source;
	spout_update(spout, settings);
	return spout;
}

static void drop_texture(struct spout_source *spout)
{
	if (spout->texture) {
		obs_enter_graphics();
		gs_texture_destroy(spout->texture);
		obs_leave_graphics();
		spout->texture = NULL;
	}
}

static void spout_destroy(void *data)
{
	struct spout_source *spout = data;
	drop_texture(spout);
	bfree(spout);
}

static void spout_defaults(obs_data_t *settings)
{
	obs_data_set_default_string(settings, "sender", "");
}

/* Opens the texture of the sender, or lets go of the one there was. */
static void open_texture(struct spout_source *spout)
{
	spout->reopen = false;
	drop_texture(spout);
#ifdef _WIN32
	if (!spout->handle)
		return;
	obs_enter_graphics();
	spout->texture = gs_texture_open_shared(spout->handle);
	obs_leave_graphics();
	if (spout->texture) {
		spout->retry_wait = 0;
		return;
	}
	spout->retry_wait = spout->retry_wait ? spout->retry_wait * 2 : SPOUT_RETRY_NS;
	if (spout->retry_wait > SPOUT_RETRY_MAX_NS)
		spout->retry_wait = SPOUT_RETRY_MAX_NS;
	spout->retry_at = os_gettime_ns() + spout->retry_wait;
	if (!spout->warned) {
		blog(LOG_WARNING, "[spout2] the shared picture of the sender could not be opened");
		spout->warned = true;
	}
#endif
}

/* Reads the description of the sender and notes whether its texture has to be
 * opened again. */
static void check_sender(struct spout_source *spout)
{
	uint64_t now = os_gettime_ns();
	if (now - spout->last_check < SPOUT_CHECK_NS)
		return;
	spout->last_check = now;

	struct spout_info info = {0};
	char name[SPOUT_NAME_SIZE];
	bool found = false;
#ifdef _WIN32
	found = current_sender(spout, name) && read_shared(name, &info, sizeof(info)) && info.handle && info.width &&
		info.height;
#else
	(void)name;
	(void)current_sender;
#endif
	if (!found) {
		if (spout->handle) {
			blog(LOG_INFO, "[spout2] the sender is gone");
			spout->handle = 0;
			spout->width = spout->height = 0;
			spout->reopen = true;
		}
		return;
	}
	if (info.handle != spout->handle || info.width != spout->width || info.height != spout->height) {
		blog(LOG_INFO, "[spout2] sender '%s': %ux%u, format %u", name, info.width, info.height, info.format);
		spout->handle = info.handle;
		spout->width = info.width;
		spout->height = info.height;
		spout->reopen = true;
		spout->retry_wait = 0;
		spout->warned = false;
	} else if (!spout->texture && spout->retry_wait && now >= spout->retry_at) {
		spout->reopen = true;
	}
}

/* Also while no canvas shows the source: it must have a picture to be recorded
 * without background. */
static void spout_tick(void *data, float seconds)
{
	struct spout_source *spout = data;
	(void)seconds;
	check_sender(spout);
	if (spout->reopen)
		open_texture(spout);
}

static void spout_render(void *data, gs_effect_t *effect)
{
	struct spout_source *spout = data;
	(void)effect;

	if (spout->texture)
		obs_source_draw(spout->texture, 0, 0, 0, 0, false);
}

static uint32_t spout_width(void *data)
{
	struct spout_source *spout = data;
	return spout->texture ? spout->width : 0;
}

static uint32_t spout_height(void *data)
{
	struct spout_source *spout = data;
	return spout->texture ? spout->height : 0;
}

#ifdef _WIN32
static bool add_sender(void *param, const char *name)
{
	obs_property_list_add_string(param, name, name);
	return true;
}
#endif

static obs_properties_t *spout_properties(void *data)
{
	(void)data;
	obs_properties_t *properties = obs_properties_create();
	obs_property_t *senders =
		obs_properties_add_list(properties, "sender", "Sender", OBS_COMBO_TYPE_LIST, OBS_COMBO_FORMAT_STRING);
#ifdef _WIN32
	each_sender(add_sender, senders);
#else
	(void)senders;
#endif
	return properties;
}

static struct obs_source_info spout_info = {
	.id = "sharkstream_spout2",
	.type = OBS_SOURCE_TYPE_INPUT,
	.output_flags = OBS_SOURCE_VIDEO | OBS_SOURCE_DO_NOT_DUPLICATE,
	.get_name = spout_get_name,
	.create = spout_create,
	.destroy = spout_destroy,
	.update = spout_update,
	.get_defaults = spout_defaults,
	.get_properties = spout_properties,
	.video_tick = spout_tick,
	.video_render = spout_render,
	.get_width = spout_width,
	.get_height = spout_height,
	.icon_type = OBS_ICON_TYPE_CUSTOM,
};

/* Makes the source known to the engine (once, after it started). */
void ss_spout_register(void)
{
	obs_register_source(&spout_info);
}
