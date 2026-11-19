/* keeper: what runs in a sandpad -Z/--daemon sandbox instead of an app.
 *
 * A sandbox is its first app's: bwrap's init, pid 1 of the pid namespace,
 * exits when that app does, and the kernel then kills whatever else runs
 * there — the commands of later runs that joined it (join.rs) included.
 * A --daemon sandbox has no first app: a daemon outside starts it with
 * this program in the app's place, and every command, the first one too,
 * joins it. The daemon counts the runs (join.rs) and stops the sandbox
 * when the last of them is done; until then this only has to be there.
 *
 *   cc -O2 -o keeper keeper.c
 */
#include <unistd.h>

int main(void)
{
	for (;;)
		pause();
}
