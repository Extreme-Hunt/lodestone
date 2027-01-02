# For the tests in this folder that run in an empty container.
say() { echo "ok    $*"; }
fail() { echo "WRONG $*" >&2; exit 1; }

# Runs a program that gets packages. Some servers of packages hardly answer: the
# next time it may pick another one, and goes on with what is there already.
get() {
    for _ in 1 2 3; do
        if timeout 240 "$@" </dev/null >/tmp/get.log 2>&1; then return; fi
        echo "      again: $*" | cut -c-100
    done
    tail -20 /tmp/get.log
    fail "getting packages"
}
