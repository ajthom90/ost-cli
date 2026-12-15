/*
 * ost-cli lite: the ost-cli speed test for small and old systems.
 *
 * The same test, flags, output and exit codes as the Rust ost-cli, in one
 * portable C file: plain HTTP only (no TLS), one process with no threads
 * (every connection is driven from one select() loop), and no stdio or
 * floating point. It is built for Nugget Linux on a Macintosh Plus (a
 * 7.8 MHz 68000 with no MMU, under uClinux), and builds on any POSIX system.
 *
 * Build-time settings (-D):
 *   OST_VERSION      version string (default "dev")
 *   OST_BUF          receive buffer, also the upload's source (default 64 KiB)
 *   OST_CONNECTIONS  default --connections (default 6)
 */
#include <errno.h>
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <signal.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/select.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <time.h>
#include <unistd.h>

#ifndef OST_VERSION
#define OST_VERSION "dev"
#endif
#ifndef OST_BUF
#define OST_BUF 65536
#endif
#ifndef OST_CONNECTIONS
#define OST_CONNECTIONS 6
#endif

#define STR_(x) #x
#define STR(x) STR_(x)

typedef uint64_t u64;

#define EXIT_OK 0
#define EXIT_USAGE 1
#define EXIT_NETWORK 2
#define EXIT_PARTIAL 4
#define EXIT_INTERRUPTED 130

#define SEC 1000000ULL               /* time is in microseconds */
#define PROBE_TIMEOUT (10 * SEC)     /* connectivity check, each ping sample */
#define PING_SAMPLES 10
#define UPLOAD_CHUNK 1048576UL       /* bytes per POST, as the Rust client */
#define UPLOAD_CHUNK_STR "1048576"
#define PROBE_MAX_BODY 4096          /* a probe drains at most this much */
#define LINE_MAX_ 256                /* a header line kept for parsing */
#define HDR_TOTAL_MAX 65536          /* all of one response's headers */
#define REQ_MAX (256 + 256 + 320 + (int)sizeof(OST_VERSION))
#define ERR_MAX 200

/* ---------- small output helpers (no stdio) ---------- */

static char ob[2048];
static int olen;
static int ofd = 1;   /* where a full buffer goes: set by flush_to's callers */

static void flush_to(int fd);

static void putc_(char c)
{
	if (olen == (int)sizeof(ob))
		flush_to(ofd);
	ob[olen++] = c;
}

static void put(const char *s)
{
	while (*s)
		putc_(*s++);
}

/* Unsigned decimal, right-aligned to width w. */
static void putuw(u64 v, int w)
{
	char b[24];
	int i = sizeof(b);

	do
		b[--i] = (char)('0' + v % 10);
	while ((v /= 10) && i);
	while (w-- > (int)sizeof(b) - i)
		putc_(' ');
	while (i < (int)sizeof(b))
		putc_(b[i++]);
}

static void putu(u64 v)
{
	putuw(v, 0);
}

/* v / 10^dec with dec decimals, right-aligned to width w. */
static void putfix(u64 v, int dec, int w)
{
	u64 p = 1;
	int i, digits = 1;
	u64 ip;

	for (i = 0; i < dec; i++)
		p *= 10;
	ip = v / p;
	for (u64 t = ip; t >= 10; t /= 10)
		digits++;
	for (i = w - (digits + 1 + dec); i > 0; i--)
		putc_(' ');
	putu(ip);
	putc_('.');
	v %= p;
	while (p /= 10) {
		putc_((char)('0' + v / p));
		v %= p;
	}
}

static void flush_to(int fd)
{
	int off = 0;

	while (off < olen) {
		ssize_t n = write(fd, ob + off, (size_t)(olen - off));

		if (n < 0 && errno == EINTR)
			continue;
		if (n <= 0)
			break;
		off += (int)n;
	}
	olen = 0;
}

static void eputs(const char *s)
{
	ofd = 2;
	put(s);
	flush_to(2);
}

/* Bounded concatenation into dst (size n). */
static void cat(char *dst, size_t n, const char *s)
{
	size_t l = strlen(dst);

	while (*s && l + 1 < n)
		dst[l++] = *s++;
	dst[l] = 0;
}

static void catu(char *dst, size_t n, u64 v)
{
	char b[24];
	int i = sizeof(b) - 1;

	b[i] = 0;
	do
		b[--i] = (char)('0' + v % 10);
	while ((v /= 10) && i);
	cat(dst, n, b + i);
}

/* ---------- time and signals ---------- */

static u64 now_us(void)
{
#ifdef CLOCK_MONOTONIC
	struct timespec ts;

	if (clock_gettime(CLOCK_MONOTONIC, &ts) == 0)
		return (u64)ts.tv_sec * SEC + (u64)ts.tv_nsec / 1000;
#endif
	{
		struct timeval tv;

		gettimeofday(&tv, 0);
		return (u64)tv.tv_sec * SEC + (u64)tv.tv_usec;
	}
}

/* First Ctrl-C / SIGTERM stops the test and reports what was measured; a
 * second one exits immediately. */
static volatile sig_atomic_t cancelled;

static void on_signal(int sig)
{
	(void)sig;
	if (cancelled)
		_exit(EXIT_INTERRUPTED);
	cancelled = 1;
}

/* ---------- the server URL ---------- */

static struct {
	char host[256];    /* host[:port] as given: the Host header */
	char name[256];    /* host name or address, no brackets or port */
	char port[8];
	char prefix[256];  /* path prefix, no trailing slash */
	char raw[600];     /* scheme://host[prefix] */
	int https;
} srv;

static int is_space(char c)
{
	return c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\v' || c == '\f';
}

static void err_quoted(char *err, size_t n, const char *what, const char *s, size_t len)
{
	size_t i;

	err[0] = 0;
	cat(err, n, what);
	cat(err, n, "\"");
	for (i = 0; i < len && strlen(err) + 2 < n; i++) {
		char c[2] = { s[i], 0 };

		cat(err, n, c);
	}
	cat(err, n, "\"");
}

/* Mirrors the Rust parse_server_url; 0 on success, else err is set. */
static int parse_url(const char *in, char *err, size_t errn)
{
	const char *s = in, *e, *sep, *auth, *path, *at, *h, *port = 0;
	size_t len, hlen, plen, i;
	char scheme[8];

	while (is_space(*s))
		s++;
	e = s + strlen(s);
	while (e > s && is_space(e[-1]))
		e--;
	len = (size_t)(e - s);
	if (!len) {
		cat(err, errn, "server URL is required");
		return -1;
	}
	sep = 0;
	for (i = 0; i + 3 <= len; i++)
		if (s[i] == ':' && s[i + 1] == '/' && s[i + 2] == '/') {
			sep = s + i;
			break;
		}
	if (!sep || sep - s >= (int)sizeof(scheme)) {
		const char *c = memchr(s, ':', len);
		size_t sl = sep ? (size_t)(sep - s) : c ? (size_t)(c - s) : 0;

		err_quoted(err, errn, "server URL scheme must be http or https, got ", s, sl);
		return -1;
	}
	for (i = 0; s + i < sep; i++)
		scheme[i] = (char)((s[i] >= 'A' && s[i] <= 'Z') ? s[i] + 32 : s[i]);
	scheme[i] = 0;
	if (strcmp(scheme, "http") && strcmp(scheme, "https")) {
		err_quoted(err, errn, "server URL scheme must be http or https, got ", scheme, strlen(scheme));
		return -1;
	}
	srv.https = scheme[4] == 's';

	/* Drop the fragment, then the query. */
	auth = sep + 3;
	for (h = auth; h < e; h++)
		if (*h == '#') {
			e = h;
			break;
		}
	for (h = auth; h < e; h++)
		if (*h == '?') {
			e = h;
			break;
		}
	for (path = auth; path < e && *path != '/'; path++)
		;
	/* Userinfo is not used; strip it. */
	h = auth;
	for (at = auth; at < path; at++)
		if (*at == '@')
			h = at + 1;
	hlen = (size_t)(path - h);
	if (!hlen) {
		cat(err, errn, "server URL must include a host");
		return -1;
	}
	for (i = 0; i < hlen; i++)
		if (is_space(h[i])) {
			err_quoted(err, errn, "invalid server URL: invalid host ", h, hlen);
			return -1;
		}
	if (hlen >= sizeof(srv.host)) {
		cat(err, errn, "invalid server URL: host is too long");
		return -1;
	}
	memcpy(srv.host, h, hlen);
	srv.host[hlen] = 0;

	if (h[0] == '[') {
		const char *rb = memchr(h, ']', hlen);

		if (!rb) {
			err_quoted(err, errn, "invalid server URL: invalid host ", h, hlen);
			return -1;
		}
		memcpy(srv.name, h + 1, (size_t)(rb - h - 1));
		srv.name[rb - h - 1] = 0;
		if (rb + 1 < path && rb[1] == ':')
			port = rb + 2;
	} else {
		const char *c = 0;

		for (at = h; at < path; at++)
			if (*at == ':')
				c = at;
		if (c)
			port = c + 1;
		memcpy(srv.name, h, (size_t)((c ? c : path) - h));
		srv.name[(c ? c : path) - h] = 0;
	}
	if (port) {
		size_t pl = (size_t)(path - port);
		unsigned long v = 0;

		for (i = 0; i < pl && port[i] >= '0' && port[i] <= '9' && v <= 65535; i++)
			v = v * 10 + (unsigned long)(port[i] - '0');
		if (!pl || i < pl || v > 65535) {
			err_quoted(err, errn, "invalid server URL: invalid port ", port, pl);
			return -1;
		}
		srv.port[0] = 0;
		catu(srv.port, sizeof(srv.port), v);
	} else {
		strcpy(srv.port, srv.https ? "443" : "80");
	}

	plen = (size_t)(e - path);
	while (plen && path[plen - 1] == '/')
		plen--;
	if (plen >= sizeof(srv.prefix)) {
		cat(err, errn, "invalid server URL: path is too long");
		return -1;
	}
	memcpy(srv.prefix, path, plen);
	srv.prefix[plen] = 0;
	srv.raw[0] = 0;
	cat(srv.raw, sizeof(srv.raw), scheme);
	cat(srv.raw, sizeof(srv.raw), "://");
	cat(srv.raw, sizeof(srv.raw), srv.host);
	cat(srv.raw, sizeof(srv.raw), srv.prefix);
	return 0;
}

/* ---------- connections ---------- */

static struct sockaddr_storage addr;  /* the server, found by the first dial */
static socklen_t addrlen;
static char *buf;                     /* OST_BUF bytes: receive, and upload source */
static u64 salt;

enum { C_OFF, C_IDLE, C_CONN, C_SEND, C_HDR, C_BODY, C_DEAD };
enum { B_LEN, B_CHUNK, B_CLOSE };
enum { K_SIZE, K_EXT, K_DATA, K_DATA_END, K_TRAILER };
enum { M_PROBE, M_DOWN, M_UP };

struct conn {
	int fd;
	unsigned char st, body, ck, keep, size_digits, tline;
	int status;
	u64 left;             /* body bytes (B_LEN) or chunk bytes left */
	unsigned long up_left;  /* request body bytes still to send */
	u64 req_sent;         /* body bytes sent for this request */
	unsigned short req_len, req_off, hlen;
	unsigned char status_seen, len_seen, chunked;
	unsigned char sending;   /* the response came while the body was going out */
	unsigned char answered;  /* ...and it was a 2xx: finish sending, then go on */
	unsigned gen;            /* bumped on every close: fds get reused */
	unsigned long htotal; /* header bytes of this response */
	u64 t0, t_hdr;        /* request start; headers complete */
	char reason[48];      /* "404 Not Found" */
	char req[REQ_MAX];
	char line[LINE_MAX_]; /* the header line being read */
};

struct phase {
	int mode;
	u64 bytes;            /* received payload (down) or sent body (up) */
	u64 deadline;
	int done;             /* probe: the response is complete */
	char err[ERR_MAX];    /* the first error */
};

static void conn_close(struct conn *c, int st)
{
	if (c->fd >= 0)
		close(c->fd);
	c->fd = -1;
	c->gen++;
	c->st = (unsigned char)st;
}

static void record(struct phase *ph, const char *a, const char *b)
{
	/* As the Rust client: failures after a phase ends are not errors. */
	if (ph->err[0] || (ph->mode != M_PROBE && (cancelled || now_us() >= ph->deadline)))
		return;
	cat(ph->err, sizeof(ph->err), a);
	if (b)
		cat(ph->err, sizeof(ph->err), b);
}

static void fail(struct conn *c, struct phase *ph, const char *a, const char *b)
{
	/* An upload that did not finish with a 2xx doesn't count. */
	if (ph->mode == M_UP && ph->bytes >= c->req_sent)
		ph->bytes -= c->req_sent;
	c->req_sent = 0;
	record(ph, a, b);
	conn_close(c, C_DEAD);
}

static int set_nonblock(int fd)
{
	int fl = fcntl(fd, F_GETFL, 0);

	return fl < 0 ? -1 : fcntl(fd, F_SETFL, fl | O_NONBLOCK);
}

/* Starts a non-blocking connect to sa; returns the fd, or -1 (errno set). */
static int start_connect(const struct sockaddr *sa, socklen_t len, int *pending)
{
	int one = 1, fd = socket(sa->sa_family, SOCK_STREAM, 0);

	if (fd < 0)
		return -1;
	if (fd >= FD_SETSIZE) {  /* select() can't watch it */
		close(fd);
		errno = EMFILE;
		return -1;
	}
	if (set_nonblock(fd) < 0) {
		close(fd);
		return -1;
	}
	setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
#ifdef SO_NOSIGPIPE
	setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &one, sizeof(one));
#endif
	*pending = 0;
	if (connect(fd, sa, len) == 0)
		return fd;
	if (errno == EINPROGRESS || errno == EINTR) {
		*pending = 1;
		return fd;
	}
	{
		int e = errno;

		close(fd);
		errno = e;
	}
	return -1;
}

/* Builds the next request on c and sends it once connected. */
static void conn_request(struct conn *c, struct phase *ph)
{
	char *r = c->req;
	int pending = 0;

	r[0] = 0;
	cat(r, REQ_MAX, ph->mode == M_UP ? "POST " : "GET ");
	cat(r, REQ_MAX, srv.prefix);
	cat(r, REQ_MAX, ph->mode == M_UP ? "/upload?r=" : "/downloading?r=");
	catu(r, REQ_MAX, now_us() * 1000 + ++salt);
	cat(r, REQ_MAX, " HTTP/1.1\r\nHost: ");
	cat(r, REQ_MAX, srv.host);
	cat(r, REQ_MAX, "\r\nUser-Agent: ost-cli/" OST_VERSION
	    "\r\nAccept: */*\r\nCache-Control: no-cache\r\nPragma: no-cache\r\n");
	if (ph->mode == M_PROBE)
		cat(r, REQ_MAX, "Range: bytes=0-0\r\n");
	if (ph->mode == M_UP)
		cat(r, REQ_MAX, "Content-Type: application/octet-stream\r\n"
		    "Content-Length: " UPLOAD_CHUNK_STR "\r\n");
	cat(r, REQ_MAX, "\r\n");
	c->req_len = (unsigned short)strlen(r);
	if (c->req_len >= REQ_MAX - 1) {
		fail(c, ph, "request too long (server URL)", 0);
		return;
	}
	c->req_off = 0;
	c->up_left = ph->mode == M_UP ? UPLOAD_CHUNK : 0;
	c->req_sent = 0;
	c->hlen = 0;
	c->htotal = 0;
	c->status_seen = c->len_seen = c->chunked = 0;
	c->sending = c->answered = 0;
	c->status = 0;
	c->keep = 1;
	c->left = 0;
	c->t0 = now_us();

	if (c->fd < 0) {
		c->fd = start_connect((struct sockaddr *)&addr, addrlen, &pending);
		if (c->fd < 0) {
			fail(c, ph, "connect: ", strerror(errno));
			return;
		}
	}
	c->st = pending ? C_CONN : C_SEND;
}

static int ieq(const char *a, const char *b, size_t n)
{
	size_t i;

	for (i = 0; i < n; i++) {
		char x = a[i], y = b[i];

		if (x >= 'A' && x <= 'Z')
			x = (char)(x + 32);
		if (y >= 'A' && y <= 'Z')
			y = (char)(y + 32);
		if (x != y)
			return 0;
	}
	return 1;
}

/* The status line, len bytes in c->line; 0 on success. */
static int parse_status(struct conn *c, size_t len)
{
	const char *p = c->line;
	size_t rl;

	if (len < 12 || memcmp(p, "HTTP/1.", 7) || p[8] != ' ' || p[9] < '1' || p[9] > '5' ||
	    p[10] < '0' || p[10] > '9' || p[11] < '0' || p[11] > '9')
		return -1;
	c->keep = p[7] != '0';  /* HTTP/1.0 closes unless told otherwise */
	c->status = (p[9] - '0') * 100 + (p[10] - '0') * 10 + (p[11] - '0');
	rl = len - 9;
	if (rl >= sizeof(c->reason))
		rl = sizeof(c->reason) - 1;
	memcpy(c->reason, p + 9, rl);
	c->reason[rl] = 0;
	return 0;
}

/* One header line, len bytes in c->line; 0 on success. */
static int parse_header(struct conn *c, size_t len)
{
	const char *p = c->line, *eol = p + len, *v;
	size_t nl;

	for (v = p; v < eol && *v != ':'; v++)
		;
	if (v == eol)
		return 0;
	nl = (size_t)(v - p);
	for (v++; v < eol && (*v == ' ' || *v == '\t'); v++)
		;
	while (eol > v && (eol[-1] == ' ' || eol[-1] == '\t'))
		eol--;
	if (nl == 14 && ieq(p, "content-length", 14)) {
		u64 n = 0;

		if (v == eol || *v < '0' || *v > '9')
			return -1;
		for (; v < eol && *v >= '0' && *v <= '9'; v++)
			n = n * 10 + (u64)(*v - '0');
		c->left = n;
		c->len_seen = 1;
	} else if (nl == 17 && ieq(p, "transfer-encoding", 17)) {
		c->chunked = (size_t)(eol - v) >= 7 && ieq(eol - 7, "chunked", 7);
	} else if (nl == 10 && ieq(p, "connection", 10)) {
		if ((size_t)(eol - v) >= 5 && ieq(v, "close", 5))
			c->keep = 0;
		else if ((size_t)(eol - v) >= 10 && ieq(v, "keep-alive", 10))
			c->keep = 1;
	}
	return 0;
}

/* After the blank line: how the body is framed. */
static void finish_headers(struct conn *c)
{
	if (c->chunked) {
		c->body = B_CHUNK;
		c->ck = K_SIZE;
		c->left = 0;
		c->size_digits = 0;
	} else if (c->len_seen || c->status == 204 || c->status == 304) {
		c->body = B_LEN;
	} else {
		c->body = B_CLOSE;
		c->keep = 0;
	}
}

/* A download or upload request finished well: start the next one. */
static void next_request(struct conn *c, struct phase *ph)
{
	c->req_sent = 0;  /* counted for good */
	if (!c->keep)
		conn_close(c, C_OFF);
	conn_request(c, ph);
}

static void response_done(struct conn *c, struct phase *ph)
{
	if (ph->mode == M_PROBE) {
		ph->done = 1;
		if (c->keep)
			c->st = C_IDLE;
		else
			conn_close(c, C_OFF);
		return;
	}
	if (c->status < 200 || c->status > 299) {
		/* The server refused this upload: fail() drops its bytes. */
		fail(c, ph, ph->mode == M_UP ? "upload status " : "download status ", c->reason);
		return;
	}
	if (c->sending) {
		/* Answered early (nginx does, for uploads): send the rest of the
		 * body as the Rust client and browsers do, then go on. */
		c->answered = 1;
		c->st = C_SEND;
		return;
	}
	next_request(c, ph);
}

/* Consumes body bytes; returns how many of the n were used. */
static size_t body(struct conn *c, struct phase *ph, const char *p, size_t n, int *complete)
{
	size_t used = 0, take;
	int count = ph->mode == M_DOWN && c->status >= 200 && c->status <= 299;

	*complete = 0;
	while (used < n) {
		if (c->body == B_CLOSE) {
			take = n - used;
		} else if (c->body == B_LEN || c->ck == K_DATA) {
			take = (u64)(n - used) < c->left ? n - used : (size_t)c->left;
		} else {
			/* Chunked framing: sizes, extensions, CRLFs, trailers. */
			char ch = p[used++];
			int d = ch >= '0' && ch <= '9' ? ch - '0'
			      : ch >= 'a' && ch <= 'f' ? ch - 'a' + 10
			      : ch >= 'A' && ch <= 'F' ? ch - 'A' + 10 : -1;

			switch (c->ck) {
			case K_SIZE:
				if (d >= 0 && c->size_digits < 15) {
					c->left = c->left * 16 + (u64)d;
					c->size_digits++;
				} else if (ch == '\n') {
					c->ck = c->left ? K_DATA : K_TRAILER;
					c->tline = 0;
				} else if (d >= 0) {
					return (size_t)-1;
				} else {
					c->ck = K_EXT;
				}
				break;
			case K_EXT:
				if (ch == '\n') {
					c->ck = c->left ? K_DATA : K_TRAILER;
					c->tline = 0;
				}
				break;
			case K_DATA_END:
				if (ch == '\n') {
					c->ck = K_SIZE;
					c->left = 0;
					c->size_digits = 0;
				}
				break;
			case K_TRAILER:
				if (ch == '\n') {
					if (!c->tline) {
						*complete = 1;
						return used;
					}
					c->tline = 0;
				} else if (ch != '\r') {
					c->tline = 1;
				}
				break;
			}
			continue;
		}
		if (count && now_us() < ph->deadline)
			ph->bytes += take;
		used += take;
		if (c->body != B_CLOSE) {
			c->left -= take;
			if (!c->left) {
				if (c->body == B_LEN) {
					*complete = 1;
					return used;
				}
				c->ck = K_DATA_END;
			}
		}
	}
	if (c->body == B_LEN && !c->left)
		*complete = 1;
	return used;
}

/* Handles n received bytes. */
static void feed(struct conn *c, struct phase *ph, const char *p, size_t n)
{
	size_t i = 0;
	int complete;

	while (i < n && (c->st == C_SEND || c->st == C_HDR)) {
		char ch = p[i++];
		size_t len;

		if (++c->htotal > HDR_TOTAL_MAX) {
			fail(c, ph, "response headers too large", 0);
			return;
		}
		if (ch != '\n') {
			if (c->hlen < LINE_MAX_)  /* longer lines: only the start matters */
				c->line[c->hlen++] = ch;
			continue;
		}
		len = c->hlen;
		if (len && c->line[len - 1] == '\r')
			len--;
		c->hlen = 0;
		if (!c->status_seen) {
			if (parse_status(c, len) < 0) {
				fail(c, ph, "invalid HTTP response", 0);
				return;
			}
			c->status_seen = 1;
			continue;
		}
		if (len) {
			if (parse_header(c, len) < 0) {
				fail(c, ph, "invalid HTTP response", 0);
				return;
			}
			continue;
		}
		/* The blank line ends the headers. */
		if (c->status < 200) {  /* 1xx: wait for the real response */
			c->status_seen = c->len_seen = c->chunked = 0;
			c->htotal = 0;
			continue;
		}
		finish_headers(c);
		c->t_hdr = now_us();
		c->sending = c->st == C_SEND;  /* answered before the body was sent */
		if (ph->mode == M_PROBE && !(c->body == B_LEN && c->left <= PROBE_MAX_BODY)) {
			/* A server that ignores Range: hang up, don't drain it. */
			c->keep = 0;
			response_done(c, ph);
			return;
		}
		c->st = C_BODY;
		if (c->body == B_LEN && !c->left) {
			response_done(c, ph);
			return;
		}
	}
	if (i < n && c->st == C_BODY) {
		size_t used = body(c, ph, p + i, n - i, &complete);

		if (used == (size_t)-1) {
			fail(c, ph, "invalid chunked encoding", 0);
			return;
		}
		if (complete)
			response_done(c, ph);
	}
}

static void on_readable(struct conn *c, struct phase *ph)
{
	ssize_t n = recv(c->fd, buf, OST_BUF, 0);

	if (n < 0) {
		if (errno != EAGAIN && errno != EWOULDBLOCK && errno != EINTR)
			fail(c, ph, "read: ", strerror(errno));
		return;
	}
	if (n == 0) {
		if (c->answered) {  /* answered 2xx, then hung up mid-body */
			c->keep = 0;
			next_request(c, ph);
		} else if (c->st == C_BODY && c->body == B_CLOSE) {
			c->keep = 0;
			response_done(c, ph);
		} else {
			fail(c, ph, "connection closed by server", 0);
		}
		return;
	}
	feed(c, ph, buf, (size_t)n);
}

static void on_writable(struct conn *c, struct phase *ph)
{
	if (c->st == C_CONN) {
		int e = 0;
		socklen_t l = sizeof(e);

		if (getsockopt(c->fd, SOL_SOCKET, SO_ERROR, &e, &l) < 0)
			e = errno;
		if (e) {
			fail(c, ph, "connect: ", strerror(e));
			return;
		}
		c->st = C_SEND;
		c->t0 = now_us();
	}
	while (c->st == C_SEND) {
		const char *p;
		size_t len;
		ssize_t n;
		int flags = 0;

#ifdef MSG_NOSIGNAL
		flags = MSG_NOSIGNAL;
#endif
		if (c->req_off < c->req_len) {
			p = c->req + c->req_off;
			len = c->req_len - c->req_off;
		} else if (c->up_left) {
			p = buf;
			len = c->up_left < OST_BUF ? c->up_left : OST_BUF;
		} else if (c->answered) {
			next_request(c, ph);
			return;
		} else {
			c->st = C_HDR;
			break;
		}
		n = send(c->fd, p, len, flags);
		if (n < 0) {
			if (errno != EAGAIN && errno != EWOULDBLOCK && errno != EINTR) {
				int e = errno;
				unsigned gen = c->gen;

				if (c->answered) {  /* answered 2xx, then hung up */
					c->keep = 0;
					next_request(c, ph);
					return;
				}
				/* The server may have answered (413, 500) and hung up:
				 * read that first. If that ended the request, c is on
				 * a new connection already. */
				on_readable(c, ph);
				if (c->gen == gen && c->st == C_SEND)
					fail(c, ph, "write: ", strerror(e));
			}
			return;
		}
		if (c->req_off < c->req_len) {
			c->req_off = (unsigned short)(c->req_off + n);
		} else {
			c->up_left -= (unsigned long)n;
			c->req_sent += (u64)n;
			ph->bytes += (u64)n;
		}
	}
}

/* Drives the connections until `until`, cancellation, a finished probe, or
 * until none is left alive. */
static void pump(struct conn *cs, int n, struct phase *ph, u64 until)
{
	for (;;) {
		fd_set rd, wr;
		struct timeval tv;
		int i, maxfd = -1, r;
		u64 t = now_us(), wait;

		if (cancelled || t >= until || (ph->mode == M_PROBE && ph->done))
			return;
		FD_ZERO(&rd);
		FD_ZERO(&wr);
		for (i = 0; i < n; i++) {
			struct conn *c = &cs[i];

			if (c->fd < 0)
				continue;
			if (c->st == C_CONN || c->st == C_SEND)
				FD_SET(c->fd, &wr);
			if (c->st == C_SEND || c->st == C_HDR || c->st == C_BODY)
				FD_SET(c->fd, &rd);
			if ((c->st >= C_CONN && c->st <= C_BODY) && c->fd > maxfd)
				maxfd = c->fd;
		}
		if (maxfd < 0)
			return;
		wait = until - t;
		if (wait > SEC / 4)
			wait = SEC / 4;
		tv.tv_sec = (long)(wait / SEC);
		tv.tv_usec = (suseconds_t)(wait % SEC);
		r = select(maxfd + 1, &rd, &wr, 0, &tv);
		if (r < 0) {
			if (errno == EINTR)
				continue;
			record(ph, "select: ", strerror(errno));
			return;
		}
		for (i = 0; i < n && r > 0; i++) {
			struct conn *c = &cs[i];
			int fd = c->fd;
			unsigned gen = c->gen;

			if (fd < 0)
				continue;
			/* Reads first: a server that answers an upload early
			 * (413, 500) is heard before a write fails. */
			if (FD_ISSET(fd, &rd) &&
			    (c->st == C_SEND || c->st == C_HDR || c->st == C_BODY))
				on_readable(c, ph);
			if (c->gen == gen && FD_ISSET(fd, &wr) &&
			    (c->st == C_CONN || c->st == C_SEND))
				on_writable(c, ph);
		}
	}
}

/* Bytes written to the socket that the server has not acknowledged. */
static u64 unacked(int fd)
{
	int n = 0;

#if defined(__linux__) && defined(TIOCOUTQ)
	if (ioctl(fd, TIOCOUTQ, &n) == 0 && n > 0)
		return (u64)n;
#elif defined(SO_NWRITE)
	socklen_t l = sizeof(n);

	if (getsockopt(fd, SOL_SOCKET, SO_NWRITE, &n, &l) == 0 && n > 0)
		return (u64)n;
#elif defined(FIONWRITE)
	if (ioctl(fd, FIONWRITE, &n) == 0 && n > 0)
		return (u64)n;
#else
	(void)fd;
#endif
	return 0;
}

/* ---------- the test ---------- */

struct pres {
	int ok;
	u64 bytes, us;
};

static struct {
	u64 lat_us, jit_us;
	int samples;
	struct pres down, up;
	time_t started;
} res;

static void progress_msg(int on, const char *msg)
{
	if (on) {
		ofd = 2;
		put(msg);
		put("\n");
		flush_to(2);
	}
}

/* Connects to the first address that answers; 0 on success. */
static int dial(struct conn *c, char *err, size_t errn)
{
	struct addrinfo hints, *ai, *a;
	int rc, pending;
	static char why[ERR_MAX];

	memset(&hints, 0, sizeof(hints));
	hints.ai_family = AF_UNSPEC;
	hints.ai_socktype = SOCK_STREAM;
	why[0] = 0;
	rc = getaddrinfo(srv.name, srv.port, &hints, &ai);
	if (rc && cancelled) {
		cat(err, errn, "interrupted");
		return -1;
	}
	if (rc) {
		cat(err, errn, "lookup ");
		cat(err, errn, srv.name);
		cat(err, errn, ": ");
		cat(err, errn, gai_strerror(rc));
		return -1;
	}
	for (a = ai; a && !cancelled; a = a->ai_next) {
		int fd = start_connect(a->ai_addr, a->ai_addrlen, &pending);
		u64 until = now_us() + PROBE_TIMEOUT;
		int e = 0;

		if (fd < 0) {
			why[0] = 0;
			cat(why, sizeof(why), strerror(errno));
			continue;
		}
		while (pending && !cancelled) {
			fd_set wr;
			struct timeval tv;
			u64 t = now_us(), wait;

			if (t >= until) {
				e = ETIMEDOUT;
				break;
			}
			wait = until - t < SEC / 4 ? until - t : SEC / 4;
			tv.tv_sec = 0;
			tv.tv_usec = (suseconds_t)wait;
			FD_ZERO(&wr);
			FD_SET(fd, &wr);
			if (select(fd + 1, 0, &wr, 0, &tv) > 0) {
				socklen_t l = sizeof(e);

				if (getsockopt(fd, SOL_SOCKET, SO_ERROR, &e, &l) < 0)
					e = errno;
				break;
			}
		}
		if (!e && !cancelled) {
			memcpy(&addr, a->ai_addr, a->ai_addrlen);
			addrlen = (socklen_t)a->ai_addrlen;
			c->fd = fd;
			c->st = C_IDLE;
			freeaddrinfo(ai);
			return 0;
		}
		close(fd);
		why[0] = 0;
		cat(why, sizeof(why), e ? strerror(e) : "interrupted");
	}
	freeaddrinfo(ai);
	if (cancelled) {
		cat(err, errn, "interrupted");
		return -1;
	}
	cat(err, errn, "connect: ");
	cat(err, errn, why[0] ? why : "no addresses");
	return -1;
}

/* One ranged GET on c: 0 and the time to headers, or -1 with err set. */
static int probe(struct conn *c, u64 *rtt, char *err, size_t errn)
{
	struct phase ph;

	memset(&ph, 0, sizeof(ph));
	ph.mode = M_PROBE;
	ph.deadline = now_us() + PROBE_TIMEOUT;
	if (c->st != C_IDLE)
		conn_close(c, C_OFF);
	conn_request(c, &ph);
	pump(c, 1, &ph, ph.deadline);
	if (!ph.done) {
		if (c->st != C_DEAD)
			conn_close(c, C_OFF);
		cat(err, errn, cancelled ? "interrupted" : ph.err[0] ? ph.err : "timed out");
		return -1;
	}
	if (c->status < 200 || c->status > 299) {
		cat(err, errn, "unexpected status ");
		cat(err, errn, c->reason);
		return 1;
	}
	*rtt = c->t_hdr - c->t0;
	return 0;
}

static int run_phase(int mode, int nconn, u64 dur, struct pres *out, char *err, size_t errn)
{
	struct conn *cs = calloc((size_t)nconn, sizeof(*cs));
	struct phase ph;
	u64 start, end;
	int i;

	if (!cs) {
		cat(err, errn, "out of memory");
		return -1;
	}
	memset(&ph, 0, sizeof(ph));
	ph.mode = mode;
	if (mode == M_UP)
		memset(buf, 0, OST_BUF);
	start = now_us();
	ph.deadline = start + dur;
	for (i = 0; i < nconn; i++) {
		cs[i].fd = -1;
		conn_request(&cs[i], &ph);
	}
	pump(cs, nconn, &ph, ph.deadline);
	end = now_us();
	for (i = 0; i < nconn; i++) {
		if (cs[i].fd >= 0 && mode == M_UP) {
			u64 q = unacked(cs[i].fd);

			ph.bytes = ph.bytes > q ? ph.bytes - q : 0;
		}
		conn_close(&cs[i], C_OFF);
	}
	free(cs);
	if (!ph.bytes) {
		if (ph.err[0])
			cat(err, errn, ph.err);
		else
			cat(err, errn, cancelled ? "interrupted"
			    : mode == M_UP ? "upload transferred 0 bytes" : "download transferred 0 bytes");
		return -1;
	}
	out->ok = 1;
	out->bytes = ph.bytes;
	out->us = end - start;
	return 0;
}

/* Runs the check, ping and phases; returns 0, or -1 with err set. */
static int run(int nconn, u64 dur, int skip_down, int skip_up, int prog, char *err, size_t errn)
{
	struct conn *c = calloc(1, sizeof(*c));
	static u64 s[PING_SAMPLES];
	static char e[ERR_MAX];
	int i, n = 0, rc;

	if (!c) {
		cat(err, errn, "out of memory");
		return -1;
	}
	c->fd = -1;
	res.started = time(0);

	progress_msg(prog, "Retrieving server info...");
	e[0] = 0;
	rc = cancelled ? -1 : dial(c, e, sizeof(e));
	if (cancelled && !rc) {
		rc = -1;
		cat(e, sizeof(e), "interrupted");
	}
	if (!rc) {
		u64 rtt;

		rc = probe(c, &rtt, e, sizeof(e));
	}
	if (rc) {
		cat(err, errn, rc > 0 ? "connectivity check: " : "connectivity check failed: ");
		cat(err, errn, e[0] ? e : "interrupted");
		conn_close(c, C_OFF);
		free(c);
		return -1;
	}

	progress_msg(prog, "Testing latency...");
	e[0] = 0;
	for (i = 0; i < PING_SAMPLES; i++) {
		if (cancelled) {
			e[0] = 0;
			cat(e, sizeof(e), "interrupted");
			break;
		}
		e[0] = 0;
		if (probe(c, &s[n], e, sizeof(e)) == 0)
			n++;
		else if (cancelled)
			break;
	}
	conn_close(c, C_OFF);
	free(c);
	if (!n) {
		cat(err, errn, "ping: ");
		cat(err, errn, e[0] ? e : "no successful ping samples");
		return -1;
	}
	{
		u64 sum = 0, jit = 0;

		for (i = 0; i < n; i++) {
			sum += s[i];
			if (i)
				jit += s[i] > s[i - 1] ? s[i] - s[i - 1] : s[i - 1] - s[i];
		}
		res.lat_us = (sum + (u64)n / 2) / (u64)n;
		res.jit_us = n > 1 ? (jit + (u64)(n - 1) / 2) / (u64)(n - 1) : 0;
		res.samples = n;
	}

	if (!skip_down) {
		progress_msg(prog, "Testing download speed...");
		e[0] = 0;
		if (run_phase(M_DOWN, nconn, dur, &res.down, e, sizeof(e))) {
			cat(err, errn, "download: ");
			cat(err, errn, e);
		}
	}
	if (!skip_up) {
		progress_msg(prog, "Testing upload speed...");
		e[0] = 0;
		if (run_phase(M_UP, nconn, dur, &res.up, e, sizeof(e))) {
			if (err[0])
				cat(err, errn, "; ");
			cat(err, errn, "upload: ");
			cat(err, errn, e);
		}
	}
	if (cancelled && !err[0])
		cat(err, errn, "interrupted");
	return err[0] ? -1 : 0;
}

/* ---------- output ---------- */

/* Rounds a/b to the nearest integer. */
static u64 rdiv(u64 a, u64 b)
{
	return b ? (a + b / 2) / b : 0;
}

static void put_data_used(u64 b)
{
	if (b >= 1000000000ULL) {
		putfix(rdiv(b, 10000000ULL), 2, 0);
		put(" GB");
	} else if (b >= 1000000ULL) {
		putfix(rdiv(b, 10000ULL), 2, 0);
		put(" MB");
	} else if (b >= 1000ULL) {
		putfix(rdiv(b, 10ULL), 2, 0);
		put(" KB");
	} else {
		putu(b);
		put(" B");
	}
}

/* Mbps with two decimals: bits per microsecond is Mbps. */
static u64 centi_mbps(const struct pres *p)
{
	return rdiv(p->bytes * 800, p->us);
}

static void human(void)
{
	ofd = 1;
	put("OpenSpeedTest CLI by ost-cli\nServer: ");
	put(srv.raw);
	put("\n     Latency:  ");
	putfix(rdiv(res.lat_us, 10), 2, 7);
	put(" ms   (");
	putfix(rdiv(res.jit_us, 10), 2, 0);
	put(" ms jitter)\n\n");
	if (res.down.ok) {
		put("  Download:  ");
		putfix(centi_mbps(&res.down), 2, 8);
		put(" Mbps (data used: ");
		put_data_used(res.down.bytes);
		put(")\n");
	}
	if (res.up.ok) {
		put("    Upload:  ");
		putfix(centi_mbps(&res.up), 2, 8);
		put(" Mbps (data used: ");
		put_data_used(res.up.bytes);
		put(")\n");
	}
	flush_to(1);
}

static void put_json_str(const char *s)
{
	static const char hex[] = "0123456789abcdef";

	putc_('"');
	for (; *s; s++) {
		unsigned char c = (unsigned char)*s;

		if (c == '"' || c == '\\') {
			putc_('\\');
			putc_((char)c);
		} else if (c < 0x20) {
			put("\\u00");
			putc_(hex[c >> 4]);
			putc_(hex[c & 15]);
		} else {
			putc_((char)c);
		}
	}
	putc_('"');
}

/* RFC 3339 UTC, whole seconds, from the Unix time t. */
static void put_timestamp(time_t t)
{
	long long days = (long long)t / 86400, secs = (long long)t % 86400;
	long long z, era, doe, yoe, y, doy, mp, d, m;

	if (secs < 0) {
		secs += 86400;
		days--;
	}
	/* Howard Hinnant's civil_from_days. */
	z = days + 719468;
	era = (z >= 0 ? z : z - 146096) / 146097;
	doe = z - era * 146097;
	yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
	y = yoe + era * 400;
	doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
	mp = (5 * doy + 2) / 153;
	d = doy - (153 * mp + 2) / 5 + 1;
	m = mp < 10 ? mp + 3 : mp - 9;
	y += m <= 2;
	putc_('"');
	putuw((u64)y, 4);
	putc_('-');
	if (m < 10)
		putc_('0');
	putu((u64)m);
	putc_('-');
	if (d < 10)
		putc_('0');
	putu((u64)d);
	putc_('T');
	if (secs / 3600 < 10)
		putc_('0');
	putu((u64)(secs / 3600));
	putc_(':');
	if (secs / 60 % 60 < 10)
		putc_('0');
	putu((u64)(secs / 60 % 60));
	putc_(':');
	if (secs % 60 < 10)
		putc_('0');
	putu((u64)(secs % 60));
	put("Z\"");
}

static const char *client_os(void)
{
#if defined(__APPLE__)
	return "darwin";
#elif defined(__FreeBSD__)
	return "freebsd";
#elif defined(__NetBSD__)
	return "netbsd";
#elif defined(__OpenBSD__)
	return "openbsd";
#elif defined(__linux__)
	return "linux";
#else
	return "unknown";
#endif
}

static const char *client_arch(void)
{
#if defined(__x86_64__)
	return "amd64";
#elif defined(__aarch64__)
	return "arm64";
#elif defined(__i386__)
	return "386";
#elif defined(__arm__)
	return "arm";
#elif defined(__m68k__)
	return "m68k";
#elif defined(__powerpc64__)
	return "powerpc64";
#elif defined(__powerpc__)
	return "powerpc";
#elif defined(__riscv) && __riscv_xlen == 64
	return "riscv64";
#elif defined(__s390x__)
	return "s390x";
#elif defined(__mips__)
	return "mips";
#elif defined(__loongarch64)
	return "loongarch64";
#elif defined(__sparc__) && defined(__arch64__)
	return "sparc64";
#elif defined(__sparc__)
	return "sparc";
#else
	return "unknown";
#endif
}

static void json_phase(const char *name, const struct pres *p)
{
	put("  \"");
	put(name);
	put("\": {\n    \"bandwidth_bps\": ");
	putu(rdiv(p->bytes * 8 * SEC, p->us));
	put(",\n    \"bytes\": ");
	putu(p->bytes);
	put(",\n    \"elapsed_ms\": ");
	putu(p->us / 1000);
	put("\n  },\n");
}

static void json(void)
{
	ofd = 1;
	put("{\n  \"type\": \"result\",\n  \"timestamp\": ");
	put_timestamp(res.started);
	put(",\n  \"server\": {\n    \"url\": ");
	put_json_str(srv.raw);
	put(",\n    \"scheme\": \"http\"\n  },\n  \"ping\": {\n    \"latency_ms\": ");
	putfix(res.lat_us, 3, 0);
	put(",\n    \"jitter_ms\": ");
	putfix(res.jit_us, 3, 0);
	put(",\n    \"samples\": ");
	putu((u64)res.samples);
	put("\n  },\n");
	flush_to(1);
	if (res.down.ok)
		json_phase("download", &res.down);
	if (res.up.ok)
		json_phase("upload", &res.up);
	put("  \"client\": {\n    \"version\": ");
	put_json_str(OST_VERSION);
	put(",\n    \"os\": \"");
	put(client_os());
	put("\",\n    \"arch\": \"");
	put(client_arch());
	put("\"\n  }\n}\n");
	flush_to(1);
}

/* ---------- command line ---------- */

static const char usage_line[] = "Usage: ost-cli --server <url> [flags]\n";

static void help(int fd)
{
	ofd = fd;
	put("Run an internet speed test against an OpenSpeedTest server\n"
	    "(lite build: plain HTTP only, no TLS)\n\n");
	put(usage_line);
	put("\nOptions:\n"
	    "  -s, --server <URL>        OpenSpeedTest server base URL (required, http://)\n"
	    "      --json                Emit JSON result on stdout\n"
	    "  -c, --connections <N>     Parallel HTTP streams (1-32) [default: " STR(OST_CONNECTIONS) "]\n"
	    "  -d, --duration <SECONDS>  Seconds per download/upload phase [default: 15]\n"
	    "      --no-upload           Skip upload test\n"
	    "      --no-download         Skip download test\n"
	    "  -V, --version             Print version and exit\n"
	    "  -h, --help                Print help\n"
	    "\nExamples:\n"
	    "  ost-cli -s http://192.168.0.103:3000\n"
	    "  ost-cli -s http://speedtest.example.com:3000 -d 10 --json\n");
	flush_to(fd);
}

static int usage_error(const char *a, const char *b, const char *c)
{
	ofd = 2;
	put("error: ");
	put(a);
	if (b)
		put(b);
	if (c)
		put(c);
	put("\n\n");
	put(usage_line);
	put("\nFor more information, try '--help'.\n");
	flush_to(2);
	return EXIT_USAGE;
}

/* Parses a decimal integer; 0 on success. */
static int parse_int(const char *s, long *out)
{
	long v = 0;
	int neg = *s == '-';

	if (neg || *s == '+')
		s++;
	if (!*s)
		return -1;
	for (; *s; s++) {
		if (*s < '0' || *s > '9' || v > 100000)
			return -1;
		v = v * 10 + (*s - '0');
	}
	*out = neg ? -v : v;
	return 0;
}

/* Parses seconds ("15", "2.5") into microseconds; -1 if not a number,
 * 0 if not positive. */
static long long parse_secs(const char *s)
{
	long long us = 0, unit = SEC;
	int neg = *s == '-', digits = 0, dot = 0;

	if (neg || *s == '+')
		s++;
	for (; *s; s++) {
		if (*s == '.' && !dot) {
			dot = 1;
			continue;
		}
		if (*s < '0' || *s > '9' || us > 86400LL * 1000 * (long long)SEC)
			return -1;
		digits++;
		if (!dot)
			us = us * 10 + (long long)(*s - '0') * SEC;
		else if ((unit /= 10) > 0)
			us += (long long)(*s - '0') * unit;
	}
	if (!digits)
		return -1;
	return neg ? 0 : us;
}

int main(int argc, char **argv)
{
	const char *server = 0, *conn_s = 0, *dur_s = 0;
	int json_out = 0, no_up = 0, no_down = 0, i, rc;
	long nconn = OST_CONNECTIONS;
	long long dur = 15 * (long long)SEC;
	static char err[512], uerr[ERR_MAX];
	struct sigaction sa;

	for (i = 1; i < argc; i++) {
		const char *a = argv[i], *val = 0, *eq;
		const char **dst = 0;

		if (!strcmp(a, "--")) {
			if (i + 1 < argc)
				return usage_error("unexpected argument '", argv[i + 1], "' found");
			break;
		}
		if (a[0] == '-' && a[1] == '-') {
			size_t nl;

			eq = strchr(a, '=');
			nl = eq ? (size_t)(eq - a) : strlen(a);
#define LONG(name) (nl == sizeof(name) - 1 && !strncmp(a, name, nl))
			if (LONG("--server"))
				dst = &server;
			else if (LONG("--connections"))
				dst = &conn_s;
			else if (LONG("--duration"))
				dst = &dur_s;
			else if (eq)
				return usage_error("unexpected argument '", a, "' found");
			else if (LONG("--json"))
				json_out = 1;
			else if (LONG("--insecure") || LONG("--yes"))
				;  /* accepted for compatibility: there is no TLS here */
			else if (LONG("--no-upload"))
				no_up = 1;
			else if (LONG("--no-download"))
				no_down = 1;
			else if (LONG("--version")) {
				ofd = 1;
				put("ost-cli " OST_VERSION " (lite)\n");
				flush_to(1);
				return EXIT_OK;
			} else if (LONG("--help")) {
				help(1);
				return EXIT_OK;
			} else
				return usage_error("unexpected argument '", a, "' found");
#undef LONG
			if (dst) {
				if (eq)
					val = eq + 1;
				else if (i + 1 < argc)
					val = argv[++i];
				else
					return usage_error("a value is required for '", a, "' but none was supplied");
				*dst = val;
			}
			continue;
		}
		if (a[0] == '-' && a[1]) {
			const char *f;

			for (f = a + 1; *f; f++) {
				dst = *f == 's' ? &server : *f == 'c' ? &conn_s : *f == 'd' ? &dur_s : 0;
				if (dst) {
					if (f[1])
						val = f + 1;
					else if (i + 1 < argc)
						val = argv[++i];
					else {
						char fl[3] = { '-', *f, 0 };

						return usage_error("a value is required for '", fl, "' but none was supplied");
					}
					*dst = val;
					break;
				}
				switch (*f) {
				case 'k':
				case 'y':
					break;
				case 'V':
					ofd = 1;
					put("ost-cli " OST_VERSION " (lite)\n");
					flush_to(1);
					return EXIT_OK;
				case 'h':
					help(1);
					return EXIT_OK;
				default: {
					char fl[3] = { '-', *f, 0 };

					return usage_error("unexpected argument '", fl, "' found");
				}
				}
			}
			continue;
		}
		return usage_error("unexpected argument '", a, "' found");
	}

	if (conn_s && parse_int(conn_s, &nconn))
		return usage_error("invalid value '", conn_s, "' for '--connections <N>'");
	if (dur_s && (dur = parse_secs(dur_s)) < 0)
		return usage_error("invalid value '", dur_s, "' for '--duration <SECONDS>'");

	if (!server || !*server) {
		eputs("error: --server is required\n\n");
		help(2);
		return EXIT_USAGE;
	}
	if (nconn < 1 || nconn > 32) {
		eputs("error: --connections must be between 1 and 32\n");
		return EXIT_USAGE;
	}
	if (dur <= 0) {
		eputs("error: --duration must be positive\n");
		return EXIT_USAGE;
	}
	if (parse_url(server, uerr, sizeof(uerr))) {
		ofd = 2;
		put("error: ");
		put(uerr);
		put("\n");
		flush_to(2);
		return EXIT_USAGE;
	}
	if (srv.https) {
		eputs("error: this build of ost-cli has no TLS: use the server's plain-HTTP\n"
		      "address (OpenSpeedTest serves HTTP on port 3000, e.g. http://host:3000)\n");
		return EXIT_USAGE;
	}

	buf = malloc(OST_BUF);
	if (!buf) {
		eputs("error: out of memory\n");
		return EXIT_NETWORK;
	}
	memset(&sa, 0, sizeof(sa));
	sa.sa_handler = on_signal;
	sigemptyset(&sa.sa_mask);
	sigaction(SIGINT, &sa, 0);
	sigaction(SIGTERM, &sa, 0);
	signal(SIGPIPE, SIG_IGN);

	rc = run((int)nconn, (u64)dur, no_down, no_up, !json_out && isatty(2), err, sizeof(err));

	if (json_out)
		json();
	else if (!rc || res.samples > 0)
		human();

	if (!rc)
		return EXIT_OK;
	ofd = 2;
	put("error: ");
	put(err);
	put("\n");
	flush_to(2);
	return res.down.ok || res.up.ok ? EXIT_PARTIAL : EXIT_NETWORK;
}
