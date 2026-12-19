# Test fixture: starts a child that stays alive, writes its process id to child.pid in the
# folder of the first argument, then sleeps longer than any test limit.
sleep 60 &
echo $! > "$1/child.pid"
sleep 60
