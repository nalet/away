// SPDX-License-Identifier: MPL-2.0
// One RGB rectangle in, one independent hardware-encoded IDR out.
// No network listener, shell commands, files containing pixels or cross-session references.
#define _POSIX_C_SOURCE 200809L
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <time.h>
#include <unistd.h>

#include <libavcodec/avcodec.h>
#include <libavutil/intreadwrite.h>
#include <libswscale/swscale.h>

#ifdef __APPLE__
#define ENCODER "h264_videotoolbox"
#else
#define ENCODER "h264_nvenc"
#endif

// Bound the whole exchange even when a stalled peer keeps sending one byte at a time.
static int64_t milliseconds(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC, &t)) _exit(1);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

static bool transfer(int fd, void *buffer, size_t left, short event, int64_t until) {
    struct pollfd peer = {.fd = fd, .events = event};
    uint8_t *bytes = buffer;
    while (left) {
        int64_t remaining = until - milliseconds();
        if (remaining <= 0 || poll(&peer, 1, (int)remaining) <= 0 || !(peer.revents & event)) return false;
        ssize_t n = event == POLLIN ? read(fd, bytes, left) : write(fd, bytes, left);
        if (n < 0 && (errno == EAGAIN || errno == EINTR)) continue;
        if (n <= 0) return false;
        bytes += n;
        left -= (size_t)n;
    }
    return true;
}

// Check the stream shape before passing it to the browser. No prior frame is needed.
static bool independent(const AVPacket *packet) {
    if (packet->size < 16 || packet->size > 8 * 1024 * 1024 || !(packet->flags & AV_PKT_FLAG_KEY)) return false;
    const uint8_t *p = packet->data;
    if (AV_RB32(p) != 1) return false;
    bool sps = false, pps = false;
    for (int i = 0; i + 3 < packet->size; ++i) {
        if (AV_RB24(p + i) != 1) continue;
        switch (p[i + 3] & 31) {
        case 7:
            if (i + 6 >= packet->size || p[i + 4] != 66 || p[i + 6] > 52) return false;
            sps = true;
            break;
        case 8: pps = sps; break;
        case 5: return pps;
        case 1: return false;
        }
    }
    return false;
}

static bool encode(const AVCodec *codec, uint8_t *rgb, int width, int height, AVPacket *packet) {
    AVCodecContext *context = avcodec_alloc_context3(codec);
    AVFrame *frame = av_frame_alloc();
    AVDictionary *options = NULL;
    struct SwsContext *converter = NULL;
    bool ok = false;
    if (!context || !frame) goto done;
    context->width = frame->width = width;
    context->height = frame->height = height;
    context->pix_fmt = frame->format = AV_PIX_FMT_NV12;
    context->time_base = (AVRational){1, 30};
    context->framerate = (AVRational){30, 1};
    context->gop_size = 1;
    context->max_b_frames = 0;
    frame->pts = 0;
    frame->pict_type = AV_PICTURE_TYPE_I;
    const char *settings =
#ifdef __APPLE__
        "allow_sw=0:realtime=1:profile=baseline:level=5.2";
    context->bit_rate = (int64_t)width * height * 12;
#else
        "preset=p2:tune=ull:delay=0:zerolatency=1:profile=baseline:level=5.2:rc=constqp:qp=22";
#endif
    if (av_dict_parse_string(&options, settings, "=", ":", 0) < 0 ||
        avcodec_open2(context, codec, &options) < 0 || av_dict_count(options)) goto done;
    if (av_frame_get_buffer(frame, 32) < 0) goto done;

    converter = sws_getContext(width, height, AV_PIX_FMT_RGB24, width, height, AV_PIX_FMT_NV12,
                               SWS_FAST_BILINEAR, NULL, NULL, NULL);
    const uint8_t *src[4] = {rgb};
    const int strides[4] = {width * 3};
    if (!converter || sws_scale(converter, src, strides, 0, height, frame->data, frame->linesize) != height) goto done;
    if (avcodec_send_frame(context, frame) < 0 || avcodec_send_frame(context, NULL) < 0) goto done;
    ok = avcodec_receive_packet(context, packet) == 0 && independent(packet);
done:
    sws_freeContext(converter);
    av_dict_free(&options);
    av_frame_free(&frame);
    avcodec_free_context(&context);
    return ok;
}

static void serve(int fd, const AVCodec *codec) {
    const int64_t until = milliseconds() + 200;
    uint8_t header[8];
    if (fcntl(fd, F_SETFL, O_NONBLOCK) < 0 ||
        !transfer(fd, header, sizeof(header), POLLIN, until) || memcmp(header, "AW01", 4)) return;
    int w = AV_RB16(header + 4), h = AV_RB16(header + 6);
    if (w < 256 || h < 256 || w > 4096 || h > 4096 || (w | h) & 1 || w * h > 3840 * 2160) return;
    size_t length = (size_t)w * h * 3;
    uint8_t *rgb = av_mallocz(length + AV_INPUT_BUFFER_PADDING_SIZE);
    AVPacket *packet = av_packet_alloc();
    if (rgb && packet && transfer(fd, rgb, length, POLLIN, until) && encode(codec, rgb, w, h, packet)) {
        uint32_t bytes = htonl((uint32_t)packet->size);
        if (transfer(fd, &bytes, sizeof(bytes), POLLOUT, until)) transfer(fd, packet->data, packet->size, POLLOUT, until);
    }
    av_packet_free(&packet);
    av_free(rgb);
}

static int listener(const char *path) {
    struct sockaddr_un addr = {.sun_family = AF_UNIX};
    if (!path || path[0] != '/' || strlen(path) >= sizeof(addr.sun_path)) return -1;
    memcpy(addr.sun_path, path, strlen(path) + 1);
    umask(0177);
    int fd = socket(AF_UNIX, SOCK_STREAM, 0);
    if (fd < 0) return -1;
    if (bind(fd, (struct sockaddr *)&addr, sizeof(addr))) {
        // Reclaim only our own stale socket in the pod's private directory after restart.
        struct stat entry;
        if (errno != EADDRINUSE || lstat(path, &entry) || !S_ISSOCK(entry.st_mode) || entry.st_uid != geteuid()) return -1;
        int check = socket(AF_UNIX, SOCK_STREAM, 0);
        if (check < 0 || fcntl(check, F_SETFL, O_NONBLOCK) ||
            connect(check, (struct sockaddr *)&addr, sizeof(addr)) == 0 || errno != ECONNREFUSED) return -1;
        close(check);
        if (unlink(path) || bind(fd, (struct sockaddr *)&addr, sizeof(addr))) return -1;
    }
    return listen(fd, 1) == 0 ? fd : -1;
}

static bool probe(const AVCodec *codec) {
    AVPacket *packet = av_packet_alloc();
    uint8_t *rgb = av_mallocz(512 * 512 * 3 + AV_INPUT_BUFFER_PADDING_SIZE);
    bool ok = packet && rgb && encode(codec, rgb, 512, 512, packet);
    av_packet_free(&packet);
    av_free(rgb);
    return ok;
}

// Explicit handlers also work as PID 1 of the sidecar.
static void stop(int sig) {
    _exit(128 + sig);
}

int main(int argc, char **argv) {
    av_log_set_level(AV_LOG_QUIET);
    const AVCodec *codec = avcodec_find_encoder_by_name(ENCODER);
    if (!codec) return 1;
    if (argc == 2 && !strcmp(argv[1], "--check")) return 0;
    bool testing = argc == 2 && !strcmp(argv[1], "--probe");
    struct rlimit none = {0, 0};
    if ((!testing && argc != 1) || setrlimit(RLIMIT_CORE, &none) || signal(SIGPIPE, SIG_IGN) == SIG_ERR ||
        signal(SIGALRM, stop) == SIG_ERR || signal(SIGTERM, stop) == SIG_ERR || signal(SIGINT, stop) == SIG_ERR) return 1;
    // Pay the one-time driver loading cost before the gateway's first request.
    alarm(2);
    bool ready = probe(codec);
    alarm(0);
    if (testing) return ready ? 0 : 1;
    int server = listener(getenv("AWAY_H264_SOCKET"));
    if (server < 0) return 1;
    for (;;) {
        int fd = accept(server, NULL, NULL);
        if (fd < 0) {
            if (errno == EINTR || errno == ECONNABORTED) continue;
            return 1;
        }
        // A stuck driver should restart this helper, never hold up Away.
        alarm(2);
        serve(fd, codec);
        close(fd);
        alarm(0);
    }
}
