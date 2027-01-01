/* A movie with transparency (see mov.c). */

#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

struct ss_mov;

struct ss_mov_settings {
	int width;
	int height;
	/* Pictures per second. */
	int fps_num;
	int fps_den;
	/* The sound is stereo, of 16 bits. */
	int sample_rate;
	/* How many pictures are encoded at once. */
	int threads;
};

/* Starts the file `path` (UTF-8). NULL if it cannot be, with the error. */
struct ss_mov *ss_mov_open(const char *path, const struct ss_mov_settings *settings, int *error);
/* The next picture: BGRA, `row` bytes per row. False after an error. */
bool ss_mov_picture(struct ss_mov *mov, const uint8_t *bgra, size_t row);
/* The last picture, for one more. */
bool ss_mov_repeat(struct ss_mov *mov);
/* From now on the pictures are encoded and kept in memory, not written, until
 * ss_mov_begin. No sound may be given meanwhile. */
void ss_mov_hold(struct ss_mov *mov);
/* Writes what was kept, and all that comes, without the first `skip` pictures. */
void ss_mov_begin(struct ss_mov *mov, uint64_t skip);
/* The next `count` samples of the sound. */
bool ss_mov_sound(struct ss_mov *mov, const uint8_t *samples, uint32_t count);
/* The first error so far (0: none). */
int ss_mov_error(const struct ss_mov *mov);
/* Finishes the file. Returns the first error, or 0. */
int ss_mov_close(struct ss_mov *mov);

bool ss_mov_error_is_space(int error);
void ss_mov_error_text(int error, char *text, size_t size);
