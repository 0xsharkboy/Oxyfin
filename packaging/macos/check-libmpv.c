// Usage: check-libmpv URL
//
// Plays the first frames of URL with libmpv and no output, prints the decoder in use and fails
// unless playback reaches the end of those frames. CI runs it on an HTTPS stream to check the
// TLS, demuxing and decoding of the libmpv the macOS package ships.
#include <stdio.h>

#include <mpv/client.h>

static void print_property(mpv_handle *mpv, const char *name) {
    char *value = mpv_get_property_string(mpv, name);
    printf("%s: %s\n", name, value ? value : "(unavailable)");
    mpv_free(value);
}

int main(int argc, char **argv) {
    if (argc != 2) {
        fprintf(stderr, "usage: %s URL\n", argv[0]);
        return 2;
    }
    mpv_handle *mpv = mpv_create();
    if (!mpv) {
        return 1;
    }
    mpv_set_option_string(mpv, "terminal", "yes");
    mpv_set_option_string(mpv, "msg-level", "all=warn");
    mpv_set_option_string(mpv, "vo", "null");
    mpv_set_option_string(mpv, "ao", "null");
    mpv_set_option_string(mpv, "hwdec", "auto-copy");
    mpv_set_option_string(mpv, "frames", "48");
    if (mpv_initialize(mpv) < 0) {
        return 1;
    }
    print_property(mpv, "mpv-version");
    print_property(mpv, "ffmpeg-version");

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
        if (event->event_id == MPV_EVENT_PLAYBACK_RESTART) {
            print_property(mpv, "file-format");
            print_property(mpv, "video-codec");
            print_property(mpv, "hwdec-current");
        }
        if (event->event_id == MPV_EVENT_END_FILE) {
            mpv_event_end_file *end = event->data;
            if (end->reason == MPV_END_FILE_REASON_EOF) {
                status = 0;
            } else {
                fprintf(stderr, "error: playback ended with reason %d: %s\n", (int)end->reason,
                        mpv_error_string(end->error));
            }
            break;
        }
    }
    mpv_terminate_destroy(mpv);
    return status;
}
