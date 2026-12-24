#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
// Pin a regular file before releasing the callback lock. Stream from the descriptor afterwards.
typedef struct {
    const char *directory;
    const char *leaf;
    size_t size;
    int file;
    int client;
    bool requested;
    prpl_relay relay;
} prpl_download;

static int prpl_download_open(prpl_download *download) {
    const char *leaf = download->leaf;
    if (!download->directory || !leaf || !*leaf || *leaf == '.' || strchr(leaf, '/') ||
        strchr(leaf, '\\'))
        return -1;
    int parent = open(download->directory, O_RDONLY | O_CLOEXEC | O_DIRECTORY | O_NOFOLLOW);
    if (parent < 0)
        return -1;
    int file = openat(parent, leaf, O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK);
    close(parent);
    if (file < 0)
        return -1;
    struct stat info;
    if (fstat(file, &info) || !S_ISREG(info.st_mode) || info.st_size < 0 ||
        (uintmax_t)info.st_size > SIZE_MAX) {
        close(file);
        return -1;
    }
    download->size = (size_t)info.st_size;
    return file;
}

static void prpl_download_pin(void *context) {
    prpl_download *download = context;
    download->requested = true;
    download->file = prpl_download_open(download);
}

static void prpl_download_send(prpl_download *download) {
    int socket = download->client;
    if (download->file < 0) {
        prpl_http_send_all(socket, PRPL_HTTP_FILE_ERROR, strlen(PRPL_HTTP_FILE_ERROR));
        return;
    }
    char header[256];
    int length = snprintf(header, sizeof(header), PRPL_HTTP_FILE_HEADER, download->size);
    size_t remaining = download->size;
    if (length > 0 && (size_t)length < sizeof(header) &&
        prpl_http_send_all(socket, header, (size_t)length)) {
        char buffer[8192];
        while (remaining) {
            ssize_t n = read(download->file, buffer,
                             remaining < sizeof(buffer) ? remaining : sizeof(buffer));
            if (n < 0 && errno == EINTR)
                continue;
            if (n <= 0 || !prpl_http_send_all(socket, buffer, (size_t)n))
                break;
            remaining -= (size_t)n;
        }
    }
    close(download->file);
}

static bool prpl_download_dispatch(prpl_download *download) {
    if (download->relay.requested)
        prpl_relay_send(download->client, &download->relay);
    else if (download->requested)
        prpl_download_send(download);
    else
        return false;
    return true;
}
#endif
