/* Tries mov.c on its own, without the engine, on any computer with FFmpeg:
 *
 *   cc -O2 -std=gnu17 -Imotor/puente motor/puente/pruebas/mov.c motor/puente/mov.c \
 *      -lavcodec -lavformat -lavutil -lpthread -lm -o prueba-mov && ./prueba-mov salida.mov
 *
 * It records two seconds of a square that moves over nothing, with sound, opens
 * the file again and checks its size, its length, its colours and its
 * transparency. With "cortar" it stops in the middle, as if the computer went
 * down, and checks that what was recorded can be opened. With "saltar", it leaves
 * out the first pictures, as when it begins with another recording. */

#include "mov.h"

#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>

#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

/* Not a multiple of 8, to try the edges. */
#define WIDTH 638
#define HEIGHT 362
#define PICTURES 120
#define SIDE 100

#define CHECK(what)                                                    \
	do {                                                           \
		if (!(what)) {                                         \
			fprintf(stderr, "FALLO: %s (%s:%d)\n", #what,  \
				__FILE__, __LINE__);                   \
			exit(1);                                       \
		}                                                      \
	} while (0)

/* The left half opaque orange, the right one half transparent blue. */
static void draw(uint8_t *bgra, int picture)
{
	static const uint8_t orange[4] = {32, 128, 240, 255}, blue[4] = {250, 90, 10, 128};
	memset(bgra, 0, WIDTH * HEIGHT * 4);
	for (int y = 100; y < 100 + SIDE; y++) {
		for (int x = picture; x < picture + SIDE; x++)
			memcpy(bgra + (y * WIDTH + x) * 4, x < picture + SIDE / 2 ? orange : blue, 4);
	}
}

/* With `skip`, the first pictures are kept until it is known that the movie begins
 * that many later. */
static void record(const char *path, int stop_at, int skip)
{
	const struct ss_mov_settings settings = {WIDTH, HEIGHT, 60, 1, 48000, 4};
	int error = 0;
	struct ss_mov *mov = ss_mov_open(path, &settings, &error);
	CHECK(mov);
	uint8_t *bgra = malloc(WIDTH * HEIGHT * 4);
	int16_t sound[800 * 2];
	if (skip)
		ss_mov_hold(mov);
	for (int i = 0; i < PICTURES; i++) {
		if (i == stop_at)
			_exit(0);
		/* One of each four stays for one more. */
		if (i % 4 == 3) {
			CHECK(ss_mov_repeat(mov));
		} else {
			draw(bgra, i);
			CHECK(ss_mov_picture(mov, bgra, WIDTH * 4));
		}
		if (skip && i == 60)
			ss_mov_begin(mov, (uint64_t)skip);
		/* The sound begins with the first picture that stays. */
		if (i < skip)
			continue;
		for (int s = 0; s < 800; s++)
			sound[2 * s] = sound[2 * s + 1] = (int16_t)(8000 * sin((i * 800 + s) * 0.0576));
		if (skip && i < 60)
			continue;
		CHECK(ss_mov_sound(mov, (const uint8_t *)sound, 800));
	}
	free(bgra);
	CHECK(ss_mov_close(mov) == 0);
}

static int plane(const AVFrame *frame, int i, int x, int y)
{
	/* The decoder may give 12 bits. */
	int shift = frame->format == AV_PIX_FMT_YUVA444P12 ? 2 : 0;
	return ((const uint16_t *)(frame->data[i] + y * frame->linesize[i]))[x] >> shift;
}

static void near_to(const AVFrame *frame, int x, int y, const int wanted[4])
{
	for (int i = 0; i < 4; i++) {
		int value = plane(frame, i, x, y), limit = i == 3 ? 4 : 6;
		if (abs(value - wanted[i]) > limit) {
			fprintf(stderr, "FALLO: plano %d en %d,%d: %d, se esperaba %d\n", i, x, y, value, wanted[i]);
			exit(1);
		}
	}
}

/* Returns the pictures found; the first one is the number `skip`. */
static int check(const char *path, int skip)
{
	/* Y, U, V (BT.709, 10 bits) and opacity. */
	static const int orange[4] = {562, 298, 724, 1023}, blue[4] = {354, 825, 346, 514}, nothing[4] = {64, 512, 512, 0};
	AVFormatContext *file = NULL;
	CHECK(avformat_open_input(&file, path, NULL, NULL) == 0);
	CHECK(avformat_find_stream_info(file, NULL) >= 0);
	CHECK(file->nb_streams == 2);
	const AVCodecParameters *video = file->streams[0]->codecpar;
	CHECK(video->codec_id == AV_CODEC_ID_PRORES && video->width == WIDTH && video->height == HEIGHT);
	CHECK(video->codec_tag == MKTAG('a', 'p', '4', 'h'));
	CHECK(video->color_space == AVCOL_SPC_BT709);
	const AVCodec *codec = avcodec_find_decoder(AV_CODEC_ID_PRORES);
	AVCodecContext *decoder = avcodec_alloc_context3(codec);
	CHECK(avcodec_parameters_to_context(decoder, video) >= 0 && avcodec_open2(decoder, codec, NULL) == 0);
	AVPacket *packet = av_packet_alloc();
	AVFrame *frame = av_frame_alloc();
	int pictures = 0;
	int64_t samples = 0;
	bool more = true;
	while (more) {
		more = av_read_frame(file, packet) == 0;
		if (more && packet->stream_index == 1)
			samples += packet->size / 4;
		if (!more || packet->stream_index == 0)
			avcodec_send_packet(decoder, more ? packet : NULL);
		av_packet_unref(packet);
		while (avcodec_receive_frame(decoder, frame) == 0) {
			CHECK(frame->format == AV_PIX_FMT_YUVA444P10 || frame->format == AV_PIX_FMT_YUVA444P12);
			/* The repeated ones are as the one before. */
			int number = pictures + skip;
			int at = number % 4 == 3 ? number - 1 : number;
			near_to(frame, at + 20, 150, orange);
			near_to(frame, at + 80, 150, blue);
			near_to(frame, 500, 300, nothing);
			near_to(frame, WIDTH - 1, HEIGHT - 1, nothing);
			pictures++;
		}
	}
	printf("%d imágenes, %.2f s de sonido\n", pictures, (double)samples / 48000.0);
	CHECK(fabs((double)samples / 800.0 - pictures) < 62);
	avcodec_free_context(&decoder);
	avformat_close_input(&file);
	av_packet_free(&packet);
	av_frame_free(&frame);
	return pictures;
}

int main(int count, char **values)
{
	CHECK(count > 1);
	av_log_set_level(AV_LOG_ERROR);
	if (count > 2 && strcmp(values[2], "cortar") == 0) {
		if (fork() == 0)
			record(values[1], 100, 0);
		wait(NULL);
		CHECK(check(values[1], 0) >= 30);
	} else if (count > 2 && strcmp(values[2], "saltar") == 0) {
		/* 15 is shown by the one before it, which is also left out. */
		record(values[1], -1, 15);
		CHECK(check(values[1], 15) == PICTURES - 15);
	} else {
		record(values[1], -1, 0);
		CHECK(check(values[1], 0) == PICTURES);
	}
	printf("correcto\n");
	return 0;
}
