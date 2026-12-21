// C interface over the C++ Demucs engine so Rust can load it with libloading.
// Every call returns 0 on success and non-zero on error; the message from the
// last error on this thread is read with sd_last_error.

#include "engine.hpp"

#include <atomic>
#include <cstring>
#include <string>

namespace
{
thread_local std::string g_last_error;
std::atomic<bool> g_was_cancelled{false};

void set_error(const std::string &message) { g_last_error = message; }

bool continue_progress(int (*progress)(float, const char *, void *), void *user,
                       float fraction, const char *stage)
{
    if (!progress)
        return true;
    return progress(fraction, stage ? stage : "", user) != 0;
}
} // namespace

extern "C" __attribute__((visibility("default"))) int sd_load_model(const char *weights)
{
    g_last_error.clear();
    if (!weights)
    {
        set_error("The model path is missing.");
        return -1;
    }
    const std::string error = sdengine::load_model(weights);
    if (!error.empty())
    {
        set_error(error);
        return -1;
    }
    return 0;
}

extern "C" __attribute__((visibility("default"))) int sd_prepare_input(
    const char *raw, int sample_rate, int channels, const char *out,
    int (*progress)(float, const char *, void *), void *user)
{
    g_last_error.clear();
    if (!raw || !out)
    {
        set_error("The audio path is missing.");
        return -1;
    }
    const std::string error = sdengine::prepare_input(
        raw, sample_rate, channels, out,
        [&](float fraction, const char *stage) {
            return continue_progress(progress, user, fraction, stage);
        });
    if (!error.empty())
    {
        set_error(error);
        return -1;
    }
    return 0;
}

extern "C" __attribute__((visibility("default"))) int sd_separate(
    const char *prepared, const char *out_dir, int threads, int compute_threads,
    int use_gpu, int shifts, int (*progress)(float, const char *, void *), void *user)
{
    g_last_error.clear();
    if (!prepared || !out_dir)
    {
        set_error("The audio path is missing.");
        return -1;
    }
    sdengine::SeparateOptions opts;
    opts.threads = threads < 1 ? 1 : threads;
    opts.computeThreads = compute_threads;
    opts.gpu = use_gpu != 0;
    opts.shifts = shifts < 1 ? 1 : shifts;
    const sdengine::SeparateResult result = sdengine::separate(
        prepared, out_dir, opts,
        [&](float fraction, const char *stage) {
            return continue_progress(progress, user, fraction, stage);
        });
    g_was_cancelled.store(result.cancelled);
    if (!result.ok)
    {
        if (result.cancelled)
        {
            set_error("Cancelled");
        }
        else if (!result.error.empty())
        {
            set_error(result.error);
        }
        else
        {
            set_error("Separation failed.");
        }
        return -1;
    }
    return 0;
}

extern "C" __attribute__((visibility("default"))) void sd_request_cancel(void)
{
    sdengine::request_cancel();
}

extern "C" __attribute__((visibility("default"))) int sd_was_cancelled(void)
{
    return g_was_cancelled.load() ? 1 : 0;
}

extern "C" __attribute__((visibility("default"))) int sd_last_error(char *out, int cap)
{
    if (!out || cap <= 0)
        return 0;
    const int count = static_cast<int>(g_last_error.size());
    const int copied = count < cap - 1 ? count : cap - 1;
    if (copied > 0)
        std::memcpy(out, g_last_error.data(), static_cast<size_t>(copied));
    out[copied] = '\0';
    return copied;
}
