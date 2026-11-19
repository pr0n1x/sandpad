/* detach: the minder of a sandpad --detach run.
 *
 * It starts the command and stays for as long as it lives, standing in
 * the sandbox for the `sandpad` that has already returned (join.rs).
 * Descriptor 3 is where to say that the command couldn't be started,
 * closed without a word once it has; descriptor 4, if open, is the run's
 * share of a --daemon sandbox, held by being open here. The command gets
 * neither, nor anything else above its standard three: its children
 * would keep the sandbox up after it.
 *
 *   cc -O2 -o detach detach.c
 */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/wait.h>
#include <unistd.h>

#define SAY 3

int main(int argc, char **argv)
{
	/* started from memory it would otherwise be named by a number */
	prctl(PR_SET_NAME, "sandpad-detach");
	if (argc < 2) {
		dprintf(SAY, "usage: sandpad-detach COMMAND [ARGS...]");
		return 2;
	}

	/* the command's exec closes the write end; an errno comes only if
	 * there was no exec */
	int started[2];
	if (pipe2(started, O_CLOEXEC) < 0) {
		dprintf(SAY, "pipe: %s", strerror(errno));
		return 127;
	}
	pid_t cmd = fork();
	if (cmd < 0) {
		dprintf(SAY, "fork: %s", strerror(errno));
		return 127;
	}
	if (cmd == 0) {
		close_range(3, ~0U, CLOSE_RANGE_CLOEXEC);
		execvp(argv[1], argv + 1);
		int e = errno;
		if (write(started[1], &e, sizeof e) < 0)
			_exit(126);
		_exit(127);
	}
	close(started[1]);
	int e;
	if (read(started[0], &e, sizeof e) == (ssize_t)sizeof e) {
		dprintf(SAY, "%s: %s", argv[1], strerror(e));
		return 127;
	}
	close(started[0]);
	close(SAY);

	int status = 0;
	while (waitpid(cmd, &status, 0) < 0 && errno == EINTR)
		;
	return WIFEXITED(status) ? WEXITSTATUS(status) : 128 + WTERMSIG(status);
}
