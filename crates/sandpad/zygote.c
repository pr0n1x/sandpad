/* zygote: sandpad -Z/--linger's keeper inside the sandbox.
 *
 * A sandbox is its first app's: bwrap's init, pid 1 of the pid namespace,
 * exits when that app does, and the kernel then kills whatever else runs
 * there — the commands of later runs that joined it (join.rs) included.
 * With --linger this program is what bwrap's init starts and waits for
 * instead: it runs the app as its child, and when the app is done stays
 * for as long as joined commands are still in the sandbox, then exits
 * with the app's status. The sandbox so ends with its last command, not
 * its first.
 *
 * A joined command is told from the sandbox's own processes (the session
 * bus, the app's leftovers) by its parent: the joining `sandpad` outside
 * the pid namespace, which reads as parent 0 from inside. Only bwrap's
 * init has that otherwise. Nothing announces a command's arrival or exit
 * to a process that isn't its parent, so /proc is looked through a few
 * times a second.
 *
 *   cc -O2 -o zygote zygote.c
 */
#define _GNU_SOURCE
#include <ctype.h>
#include <dirent.h>
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

/* how many processes besides pid 1 have a parent outside this pid namespace */
static int joined(void)
{
	DIR *proc = opendir("/proc");
	if (!proc)
		return 0;
	int n = 0;
	struct dirent *e;
	while ((e = readdir(proc))) {
		if (!isdigit((unsigned char)e->d_name[0]) || atoi(e->d_name) == 1)
			continue;
		char path[64], stat[512];
		snprintf(path, sizeof path, "/proc/%s/stat", e->d_name);
		FILE *f = fopen(path, "r");
		if (!f)
			continue; /* gone meanwhile */
		size_t len = fread(stat, 1, sizeof stat - 1, f);
		fclose(f);
		stat[len] = 0;
		/* "pid (comm) state ppid ...": comm may hold anything, so from its last ')' */
		char *after = strrchr(stat, ')');
		int ppid;
		if (after && sscanf(after + 1, " %*c %d", &ppid) == 1 && ppid == 0)
			n++;
	}
	closedir(proc);
	return n;
}

int main(int argc, char **argv)
{
	if (argc < 2) {
		fputs("usage: sandpad-zygote COMMAND [ARGS...]\n", stderr);
		return 2;
	}
	/* the terminal's Ctrl-C and Ctrl-\ are the app's to handle or die of:
	 * this must outlive it to report its status and keep the sandbox */
	signal(SIGINT, SIG_IGN);
	signal(SIGQUIT, SIG_IGN);
	pid_t app = fork();
	if (app < 0) {
		perror("sandpad-zygote: fork");
		return 1;
	}
	if (app == 0) {
		signal(SIGINT, SIG_DFL);
		signal(SIGQUIT, SIG_DFL);
		execvp(argv[1], argv + 1);
		fprintf(stderr, "sandpad-zygote: %s: %s\n", argv[1], strerror(errno));
		_exit(127);
	}
	int status = 0;
	while (waitpid(app, &status, 0) < 0 && errno == EINTR)
		;
	int code = WIFEXITED(status) ? WEXITSTATUS(status) : 128 + WTERMSIG(status);

	/* with the app gone, Ctrl-C ends the wait, and the sandbox with it */
	signal(SIGINT, SIG_DFL);
	signal(SIGQUIT, SIG_DFL);
	int told = 0;
	for (int n; (n = joined()) > 0;) {
		if (!told) {
			fprintf(stderr, "sandpad: the app has exited; the sandbox stays for %d joined command%s\n",
			        n, n == 1 ? "" : "s");
			told = 1;
		}
		nanosleep(&(struct timespec){ .tv_nsec = 200 * 1000 * 1000 }, NULL);
	}
	return code;
}
