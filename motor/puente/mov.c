/* A video without background: a QuickTime movie (.mov) with its transparency, in
 * ProRes 4444, which the video editors open as it is, with the sound as PCM.
 *
 * Written for SharkStream over FFmpeg (the one of the engine). It knows nothing
 * of the engine, so it can also be built and tried on its own (see
 * motor/puente/pruebas/mov.c).
 *
 * - Pictures come as BGRA, 8 bits, with the colour NOT multiplied by the
 *   opacity, and become YUV 4:4:4 of 10 bits (BT.709) with their opacity.
 * - Each picture stands on its own in ProRes, so several are encoded at once,
 *   one per thread. A picture shown for longer is encoded only once: its data is
 *   written again.
 * - The file is written in fragments and becomes an ordinary movie at the end:
 *   if the computer goes down in the middle, what was recorded can be opened.
 *
 * Everything is called from the same thread. */

#include "mov.h"

#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/buffer.h>
#include <libavutil/opt.h>

#include <emmintrin.h>
#include <stdlib.h>
#include <string.h>

/* How much each picture is reduced: constant, so a still one takes little. At 9
 * the difference cannot be seen (56 dB with a drawn figure). */
#define QUALITY 9
/* A fragment each second, in microseconds. */
#define FRAGMENT "1000000"
/* More pictures than the encoder can hold at once. */
#define PENDING 256
#define SOUND_BYTES 4 /* Stereo, 16 bits. */

/* An encoded picture and how many times it is shown. */
struct kept {
	AVPacket *packet;
	uint32_t times;
};

struct ss_mov {
	AVFormatContext *file;
	AVCodecContext *encoder;
	AVStream *video;
	AVStream *audio;
	AVBufferPool *pictures;
	AVFrame *layout; /* The sizes of the planes of a picture. */
	AVPacket *packet;
	AVPacket *copy;
	bool header;

	/* Pictures given to the encoder, and those that came back encoded. */
	uint64_t given;
	uint64_t encoded;
	/* How many times more each of the pending ones is shown. */
	uint32_t repeats[PENDING];
	/* Where the next one goes in the movie. */
	int64_t position;

	/* Encoded pictures kept until it is known where the movie begins (see
	 * ss_mov_hold), and how many pictures are still to be left out. */
	bool held;
	struct kept *kept;
	size_t kept_count;
	size_t kept_room;
	uint64_t skip;

	int64_t sound_position;
	/* The first error (of FFmpeg), or 0: nothing is written after it. */
	int error;
};

static void failed(struct ss_mov *mov, int error)
{
	if (error < 0 && !mov->error)
		mov->error = error;
}

int ss_mov_error(const struct ss_mov *mov)
{
	return mov->error;
}

bool ss_mov_error_is_space(int error)
{
	return error == AVERROR(ENOSPC);
}

void ss_mov_error_text(int error, char *text, size_t size)
{
	if (av_strerror(error, text, size) < 0 && size)
		text[0] = '\0';
}

/* ---- Colour ---- */

/* RGB of 8 bits to YUV of 10 (BT.709, limited range), in 13 fractional bits:
 * for blue, green and red. */
#define FIXED(value) ((short)((value) * 8192.0 + ((value) < 0 ? -0.5 : 0.5)))
#define LUMA(value) FIXED((value) * 876.0 / 255.0)
#define CHROMA(value) FIXED((value) * 896.0 / 255.0)

/* One of the three for 8 pixels, whose bytes are already 16 bits each. */
static inline __m128i mix(const __m128i pixels[4], __m128i weights, __m128i offset)
{
	__m128i sums[2];
	for (int i = 0; i < 2; i++) {
		__m128 a = _mm_castsi128_ps(_mm_madd_epi16(pixels[2 * i], weights));
		__m128 b = _mm_castsi128_ps(_mm_madd_epi16(pixels[2 * i + 1], weights));
		__m128i blue_green = _mm_castps_si128(_mm_shuffle_ps(a, b, _MM_SHUFFLE(2, 0, 2, 0)));
		__m128i red = _mm_castps_si128(_mm_shuffle_ps(a, b, _MM_SHUFFLE(3, 1, 3, 1)));
		sums[i] = _mm_srai_epi32(_mm_add_epi32(_mm_add_epi32(blue_green, red), offset), 13);
	}
	return _mm_packs_epi32(sums[0], sums[1]);
}

static void convert_row(const uint8_t *bgra, uint16_t *y, uint16_t *u, uint16_t *v, uint16_t *a, int width)
{
	const __m128i to_y = _mm_setr_epi16(LUMA(0.0722), LUMA(0.7152), LUMA(0.2126), 0, LUMA(0.0722), LUMA(0.7152),
					    LUMA(0.2126), 0);
	const __m128i to_u = _mm_setr_epi16(CHROMA(0.5), CHROMA(-0.385428), CHROMA(-0.114572), 0, CHROMA(0.5),
					    CHROMA(-0.385428), CHROMA(-0.114572), 0);
	const __m128i to_v = _mm_setr_epi16(CHROMA(-0.045847), CHROMA(-0.454153), CHROMA(0.5), 0, CHROMA(-0.045847),
					    CHROMA(-0.454153), CHROMA(0.5), 0);
	const __m128i from_black = _mm_set1_epi32((64 << 13) + (1 << 12));
	const __m128i from_grey = _mm_set1_epi32((512 << 13) + (1 << 12));
	const __m128i zero = _mm_setzero_si128();

	for (int x = 0; x < width; x += 8) {
		/* The last ones, if they are not 8, through a small table. */
		uint8_t few[32];
		const uint8_t *from = bgra + (size_t)x * 4;
		if (width - x < 8) {
			memset(few, 0, sizeof(few));
			memcpy(few, from, (size_t)(width - x) * 4);
			from = few;
		}
		const __m128i first = _mm_loadu_si128((const __m128i *)from);
		const __m128i second = _mm_loadu_si128((const __m128i *)(from + 16));
		const __m128i pixels[4] = {_mm_unpacklo_epi8(first, zero), _mm_unpackhi_epi8(first, zero),
					   _mm_unpacklo_epi8(second, zero), _mm_unpackhi_epi8(second, zero)};
		const __m128i opacity = _mm_packs_epi32(_mm_srli_epi32(first, 24), _mm_srli_epi32(second, 24));

		/* The rows have room for whole groups of 8 (see ss_mov_open). */
		_mm_storeu_si128((__m128i *)(y + x), mix(pixels, to_y, from_black));
		_mm_storeu_si128((__m128i *)(u + x), mix(pixels, to_u, from_grey));
		_mm_storeu_si128((__m128i *)(v + x), mix(pixels, to_v, from_grey));
		_mm_storeu_si128((__m128i *)(a + x),
				 _mm_or_si128(_mm_slli_epi16(opacity, 2), _mm_srli_epi16(opacity, 6)));
	}
}

/* ---- The file ---- */

static void write_packet(struct ss_mov *mov, AVPacket *packet, AVStream *stream, int64_t position, int64_t duration,
			 AVRational base)
{
	packet->stream_index = stream->index;
	packet->pts = packet->dts = av_rescale_q(position, base, stream->time_base);
	packet->duration = av_rescale_q(duration, base, stream->time_base);
	packet->flags |= AV_PKT_FLAG_KEY;

	if (!mov->error) {
		failed(mov, av_interleaved_write_frame(mov->file, packet));
		/* What the disk refused shows here first. */
		failed(mov, mov->file->pb->error);
	}
	av_packet_unref(packet);
}

/* Writes an encoded picture as many times as it was shown. */
static void write_picture(struct ss_mov *mov, const AVPacket *packet, uint32_t times)
{
	for (; times > 0 && !mov->error; times--) {
		if (mov->skip) {
			mov->skip--;
			continue;
		}
		failed(mov, av_packet_ref(mov->copy, packet));
		if (!mov->error)
			write_packet(mov, mov->copy, mov->video, mov->position++, 1, mov->encoder->time_base);
	}
}

static void keep_picture(struct ss_mov *mov, uint32_t times)
{
	if (mov->kept_count == mov->kept_room) {
		size_t room = mov->kept_room ? mov->kept_room * 2 : 64;
		struct kept *larger = realloc(mov->kept, room * sizeof(*larger));
		if (!larger) {
			failed(mov, AVERROR(ENOMEM));
			return;
		}
		mov->kept = larger;
		mov->kept_room = room;
	}
	AVPacket *packet = av_packet_clone(mov->packet);
	if (!packet) {
		failed(mov, AVERROR(ENOMEM));
		return;
	}
	mov->kept[mov->kept_count++] = (struct kept){packet, times};
}

/* Writes the pictures already encoded, or keeps them for later. */
static void write_encoded(struct ss_mov *mov)
{
	while (!mov->error) {
		int result = avcodec_receive_packet(mov->encoder, mov->packet);
		if (result == AVERROR(EAGAIN) || result == AVERROR_EOF)
			return;
		if (result < 0) {
			failed(mov, result);
			return;
		}
		uint32_t times = 1 + mov->repeats[mov->encoded % PENDING];
		mov->encoded++;
		if (mov->held)
			keep_picture(mov, times);
		else
			write_picture(mov, mov->packet, times);
		av_packet_unref(mov->packet);
	}
}

static int open_video(struct ss_mov *mov, const struct ss_mov_settings *settings)
{
	const AVCodec *codec = avcodec_find_encoder_by_name("prores_ks");
	if (!codec)
		return AVERROR_ENCODER_NOT_FOUND;
	mov->encoder = avcodec_alloc_context3(codec);
	mov->video = avformat_new_stream(mov->file, NULL);
	if (!mov->encoder || !mov->video)
		return AVERROR(ENOMEM);

	AVCodecContext *encoder = mov->encoder;
	encoder->width = settings->width;
	encoder->height = settings->height;
	encoder->pix_fmt = AV_PIX_FMT_YUVA444P10;
	encoder->time_base = (AVRational){settings->fps_den, settings->fps_num};
	encoder->framerate = (AVRational){settings->fps_num, settings->fps_den};
	encoder->sample_aspect_ratio = (AVRational){1, 1};
	encoder->color_primaries = AVCOL_PRI_BT709;
	encoder->color_trc = AVCOL_TRC_BT709;
	encoder->colorspace = AVCOL_SPC_BT709;
	encoder->color_range = AVCOL_RANGE_MPEG;
	encoder->flags |= AV_CODEC_FLAG_QSCALE;
	encoder->global_quality = QUALITY * FF_QP2LAMBDA;
	encoder->thread_type = FF_THREAD_FRAME;
	encoder->thread_count = settings->threads;
	if (mov->file->oformat->flags & AVFMT_GLOBALHEADER)
		encoder->flags |= AV_CODEC_FLAG_GLOBAL_HEADER;

	AVDictionary *options = NULL;
	av_dict_set(&options, "profile", "4444", 0);
	av_dict_set(&options, "vendor", "apl0", 0);
	/* The opacity comes in 8 bits. */
	av_dict_set(&options, "alpha_bits", "8", 0);
	int result = avcodec_open2(encoder, codec, &options);
	av_dict_free(&options);
	if (result < 0)
		return result;

	mov->video->time_base = encoder->time_base;
	mov->video->avg_frame_rate = encoder->framerate;
	mov->video->sample_aspect_ratio = encoder->sample_aspect_ratio;
	return avcodec_parameters_from_context(mov->video->codecpar, encoder);
}

static int open_audio(struct ss_mov *mov, const struct ss_mov_settings *settings)
{
	mov->audio = avformat_new_stream(mov->file, NULL);
	if (!mov->audio)
		return AVERROR(ENOMEM);
	AVCodecParameters *sound = mov->audio->codecpar;
	sound->codec_type = AVMEDIA_TYPE_AUDIO;
	sound->codec_id = AV_CODEC_ID_PCM_S16LE;
	sound->format = AV_SAMPLE_FMT_S16;
	sound->sample_rate = settings->sample_rate;
	av_channel_layout_default(&sound->ch_layout, 2);
	sound->bits_per_coded_sample = 16;
	sound->block_align = SOUND_BYTES;
	sound->bit_rate = (int64_t)settings->sample_rate * SOUND_BYTES * 8;
	mov->audio->time_base = (AVRational){1, settings->sample_rate};
	return 0;
}

/* The memory of the pictures: rows of whole groups of 16 pixels, used again. */
static int prepare_pictures(struct ss_mov *mov, int width, int height)
{
	mov->layout = av_frame_alloc();
	mov->packet = av_packet_alloc();
	mov->copy = av_packet_alloc();
	if (!mov->layout || !mov->packet || !mov->copy)
		return AVERROR(ENOMEM);
	int row = ((width + 31) & ~31) * 2;
	for (int plane = 0; plane < 4; plane++)
		mov->layout->linesize[plane] = row;
	mov->layout->format = AV_PIX_FMT_YUVA444P10;
	mov->layout->width = width;
	mov->layout->height = height;
	mov->pictures = av_buffer_pool_init((size_t)row * height * 4 + 64, NULL);
	return mov->pictures ? 0 : AVERROR(ENOMEM);
}

static int open_file(struct ss_mov *mov, const char *path, const struct ss_mov_settings *settings)
{
	int result = avformat_alloc_output_context2(&mov->file, NULL, "mov", path);
	if (result < 0)
		return result;
	if ((result = open_video(mov, settings)) < 0 || (result = open_audio(mov, settings)) < 0 ||
	    (result = prepare_pictures(mov, settings->width, settings->height)) < 0)
		return result;
	if ((result = avio_open(&mov->file->pb, path, AVIO_FLAG_WRITE)) < 0)
		return result;

	AVDictionary *options = NULL;
	av_dict_set(&options, "movflags", "hybrid_fragmented", 0);
	av_dict_set(&options, "frag_duration", FRAGMENT, 0);
	result = avformat_write_header(mov->file, &options);
	av_dict_free(&options);
	mov->header = result >= 0;
	return result;
}

static void release(struct ss_mov *mov)
{
	if (mov->file && mov->file->pb)
		failed(mov, avio_closep(&mov->file->pb));
	avformat_free_context(mov->file);
	avcodec_free_context(&mov->encoder);
	av_frame_free(&mov->layout);
	av_packet_free(&mov->packet);
	av_packet_free(&mov->copy);
	av_buffer_pool_uninit(&mov->pictures);
	for (size_t i = 0; i < mov->kept_count; i++)
		av_packet_free(&mov->kept[i].packet);
	free(mov->kept);
	free(mov);
}

struct ss_mov *ss_mov_open(const char *path, const struct ss_mov_settings *settings, int *error)
{
	struct ss_mov *mov = calloc(1, sizeof(*mov));
	if (!mov) {
		*error = AVERROR(ENOMEM);
		return NULL;
	}
	*error = open_file(mov, path, settings);
	if (*error < 0) {
		release(mov);
		return NULL;
	}
	return mov;
}

bool ss_mov_picture(struct ss_mov *mov, const uint8_t *bgra, size_t row)
{
	/* The one before will not be shown any longer: what is ready can go. */
	write_encoded(mov);
	if (mov->error)
		return false;

	AVFrame *frame = av_frame_alloc();
	if (!frame || !(frame->buf[0] = av_buffer_pool_get(mov->pictures))) {
		av_frame_free(&frame);
		failed(mov, AVERROR(ENOMEM));
		return false;
	}
	const AVFrame *layout = mov->layout;
	uint8_t *plane = (uint8_t *)(((uintptr_t)frame->buf[0]->data + 63) & ~(uintptr_t)63);
	for (int i = 0; i < 4; i++) {
		frame->data[i] = plane;
		frame->linesize[i] = layout->linesize[i];
		plane += (size_t)layout->linesize[i] * layout->height;
	}
	frame->format = layout->format;
	frame->width = layout->width;
	frame->height = layout->height;
	frame->color_primaries = mov->encoder->color_primaries;
	frame->color_trc = mov->encoder->color_trc;
	frame->colorspace = mov->encoder->colorspace;
	frame->color_range = mov->encoder->color_range;
	frame->quality = mov->encoder->global_quality;
	frame->pts = (int64_t)mov->given;
	for (int y = 0; y < layout->height; y++) {
		convert_row(bgra + (size_t)y * row, (uint16_t *)(frame->data[0] + (size_t)y * frame->linesize[0]),
			    (uint16_t *)(frame->data[1] + (size_t)y * frame->linesize[1]),
			    (uint16_t *)(frame->data[2] + (size_t)y * frame->linesize[2]),
			    (uint16_t *)(frame->data[3] + (size_t)y * frame->linesize[3]), layout->width);
	}

	mov->repeats[mov->given % PENDING] = 0;
	mov->given++;
	/* It waits here when all the threads are busy. */
	failed(mov, avcodec_send_frame(mov->encoder, frame));
	av_frame_free(&frame);
	return !mov->error;
}

bool ss_mov_repeat(struct ss_mov *mov)
{
	if (mov->given)
		mov->repeats[(mov->given - 1) % PENDING]++;
	return !mov->error;
}

void ss_mov_hold(struct ss_mov *mov)
{
	mov->held = true;
}

void ss_mov_begin(struct ss_mov *mov, uint64_t skip)
{
	if (!mov->held)
		return;
	mov->held = false;
	mov->skip = skip;
	for (size_t i = 0; i < mov->kept_count; i++) {
		write_picture(mov, mov->kept[i].packet, mov->kept[i].times);
		av_packet_free(&mov->kept[i].packet);
	}
	mov->kept_count = 0;
}

bool ss_mov_sound(struct ss_mov *mov, const uint8_t *samples, uint32_t count)
{
	AVPacket *packet = av_packet_alloc();
	if (!packet || av_new_packet(packet, (int)count * SOUND_BYTES) < 0) {
		av_packet_free(&packet);
		failed(mov, AVERROR(ENOMEM));
		return false;
	}
	memcpy(packet->data, samples, (size_t)count * SOUND_BYTES);
	write_packet(mov, packet, mov->audio, mov->sound_position, count,
		     (AVRational){1, mov->audio->codecpar->sample_rate});
	mov->sound_position += count;
	av_packet_free(&packet);
	return !mov->error;
}

int ss_mov_close(struct ss_mov *mov)
{
	ss_mov_begin(mov, 0);
	if (!mov->error) {
		failed(mov, avcodec_send_frame(mov->encoder, NULL));
		write_encoded(mov);
	}
	/* Also after an error: what there is can still be opened. */
	if (mov->header) {
		int result = av_write_trailer(mov->file);
		failed(mov, result);
	}
	if (mov->file->pb)
		failed(mov, mov->file->pb->error);
	int error = mov->error;
	release(mov);
	return error;
}
