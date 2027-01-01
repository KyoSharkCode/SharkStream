/* For the test of the engine (SharkStream.exe --probar-motor): opens a movie
 * made by mov.c and reads a few points of one of its pictures. */

#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>

#include <stdbool.h>
#include <stdint.h>

/* The values of a pixel, all of 10 bits: Y, U, V and opacity. */
static void read_point(const AVFrame *frame, uint32_t x, uint32_t y, uint16_t *out)
{
	/* The decoder may give 12 bits. */
	int shift = frame->format == AV_PIX_FMT_YUVA444P12 ? 2 : 0;
	for (int plane = 0; plane < 4; plane++) {
		const uint8_t *row = frame->data[plane] + (size_t)y * frame->linesize[plane];
		out[plane] = (uint16_t)(((const uint16_t *)row)[x] >> shift);
	}
}

/* Reads `count` points (x, y) of the picture number `wanted` of the movie into
 * `values`, four for each. Also gives its size, how many pictures and samples of sound the
 * movie has. False if it cannot be opened or has no such picture. */
bool ss_movie_look(const char *path, uint32_t wanted, const uint32_t *points, uint32_t count, uint16_t *values,
		   uint32_t *width, uint32_t *height, uint32_t *pictures, uint32_t *samples)
{
	AVFormatContext *file = NULL;
	AVCodecContext *decoder = NULL;
	AVPacket *packet = av_packet_alloc();
	AVFrame *frame = av_frame_alloc();
	bool found = false;
	*width = *height = *pictures = *samples = 0;

	if (!packet || !frame || avformat_open_input(&file, path, NULL, NULL) < 0 ||
	    avformat_find_stream_info(file, NULL) < 0)
		goto done;
	int video = av_find_best_stream(file, AVMEDIA_TYPE_VIDEO, -1, -1, NULL, 0);
	if (video < 0)
		goto done;
	const AVCodec *codec = avcodec_find_decoder(file->streams[video]->codecpar->codec_id);
	decoder = codec ? avcodec_alloc_context3(codec) : NULL;
	if (!decoder || avcodec_parameters_to_context(decoder, file->streams[video]->codecpar) < 0)
		goto done;
	*width = (uint32_t)decoder->width;
	*height = (uint32_t)decoder->height;
	/* One picture in, one picture out. */
	decoder->thread_count = 1;
	if (avcodec_open2(decoder, codec, NULL) < 0)
		goto done;

	while (av_read_frame(file, packet) == 0) {
		if (packet->stream_index != video) {
			*samples += (uint32_t)packet->size / 4;
		} else if ((*pictures)++ == wanted && avcodec_send_packet(decoder, packet) == 0 &&
			   avcodec_receive_frame(decoder, frame) == 0 &&
			   (frame->format == AV_PIX_FMT_YUVA444P10 || frame->format == AV_PIX_FMT_YUVA444P12)) {
			found = true;
			for (uint32_t i = 0; i < count; i++) {
				uint32_t x = points[2 * i], y = points[2 * i + 1];
				if (x < (uint32_t)frame->width && y < (uint32_t)frame->height)
					read_point(frame, x, y, values + 4 * i);
				else
					found = false;
			}
		}
		av_packet_unref(packet);
	}
done:
	avcodec_free_context(&decoder);
	avformat_close_input(&file);
	av_packet_free(&packet);
	av_frame_free(&frame);
	return found;
}

/* How many tracks of sound a file has; negative if it cannot be opened. */
int ss_movie_tracks(const char *path)
{
	AVFormatContext *file = NULL;
	if (avformat_open_input(&file, path, NULL, NULL) < 0)
		return -1;
	int count = avformat_find_stream_info(file, NULL) < 0 ? -1 : 0;
	for (unsigned int i = 0; count >= 0 && i < file->nb_streams; i++)
		count += file->streams[i]->codecpar->codec_type == AVMEDIA_TYPE_AUDIO;
	avformat_close_input(&file);
	return count;
}
