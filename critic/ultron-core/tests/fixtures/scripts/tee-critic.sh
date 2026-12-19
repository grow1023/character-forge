# Test fixture critic: saves the request to the file of the first argument, then runs the
# command of the other arguments (the fake critic) with the same request.
f="$1"
shift
tee "$f" | "$@"
