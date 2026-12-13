// Usage: check-libmpv URL [OPTION=VALUE...]
//
// Plays URL with libmpv and no output, by default its first 48 frames, prints the decoder in
// use and fails unless playback reaches its end. Each OPTION=VALUE sets an mpv option, such as
// end=15 to play 15 s of a stream. CI runs it through check-streams.sh to check the TLS,
// demuxing and decoding of the libmpv the macOS and AppImage packages ship.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <mpv/client.h>

static void print_property(mpv_handle *mpv, const char *name) {
    char *value = mpv_get_property_string(mpv, name);
    printf("%s: %s\n", name, value ? value : "(unavailable)");
    mpv_free(value);
}

static int set_option(mpv_handle *mpv, const char *name, const char *value) {
    int error = mpv_set_option_string(mpv, name, value);
    if (error < 0) {
        fprintf(stderr, "error: option %s=%s: %s\n", name, value, mpv_error_string(error));
    }
    return error;
}

int main(int argc, char **argv) {
    if (argc < 2) {
        fprintf(stderr, "usage: %s URL [OPTION=VALUE...]\n", argv[0]);
        return 2;
    }
    mpv_handle *mpv = mpv_create();
    if (!mpv) {
        return 1;
    }
    set_option(mpv, "terminal", "yes");
    set_option(mpv, "msg-level", "all=warn");
    set_option(mpv, "vo", "null");
    set_option(mpv, "ao", "null");
    set_option(mpv, "hwdec", "auto-copy");
    set_option(mpv, "frames", "48");
    double end = 0;
    for (int i = 2; i < argc; i++) {
        char *separator = strchr(argv[i], '=');
        if (!separator) {
            fprintf(stderr, "error: %s is not OPTION=VALUE\n", argv[i]);
            return 2;
        }
        *separator = '\0';
        if (strcmp(argv[i], "end") == 0) {
            end = atof(separator + 1);
            set_option(mpv, "frames", "all");
        }
        if (set_option(mpv, argv[i], separator + 1) < 0) {
            return 2;
        }
    }
    if (mpv_initialize(mpv) < 0) {
        return 1;
    }
    print_property(mpv, "mpv-version");
    print_property(mpv, "ffmpeg-version");

    double reached = 0;
    mpv_observe_property(mpv, 0, "playback-time", MPV_FORMAT_DOUBLE);
    const char *command[] = {"loadfile", argv[1], NULL};
    int status = 1;
    if (mpv_command(mpv, command) < 0) {
        mpv_terminate_destroy(mpv);
        return 1;
    }
    for (;;) {
        mpv_event *event = mpv_wait_event(mpv, 120);
        if (event->event_id == MPV_EVENT_NONE) {
            fprintf(stderr, "error: no end of playback within 120 s\n");
            break;
        }
        if (event->event_id == MPV_EVENT_PROPERTY_CHANGE) {
            mpv_event_property *property = event->data;
            if (property->format == MPV_FORMAT_DOUBLE) {
                reached = *(double *)property->data;
            }
        }
        if (event->event_id == MPV_EVENT_PLAYBACK_RESTART) {
            print_property(mpv, "file-format");
            print_property(mpv, "video-codec");
            print_property(mpv, "hwdec-current");
        }
        if (event->event_id == MPV_EVENT_END_FILE) {
            mpv_event_end_file *ended = event->data;
            printf("playback-time: %.1f\n", reached);
            if (ended->reason == MPV_END_FILE_REASON_EOF && reached >= end - 1) {
                status = 0;
            } else if (ended->reason == MPV_END_FILE_REASON_EOF) {
                fprintf(stderr, "error: playback stopped at %.1f s instead of %.1f s\n", reached, end);
            } else {
                fprintf(stderr, "error: playback ended with reason %d: %s\n", (int)ended->reason,
                        mpv_error_string(ended->error));
            }
            break;
        }
    }
    mpv_terminate_destroy(mpv);
    return status;
}
