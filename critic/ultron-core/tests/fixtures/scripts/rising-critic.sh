# Test fixture critic: a CRITICAL finding with scores 40, 60, 80 in sequence. The counter file is
# the first argument (an absolute path in the test folder).
cat > /dev/null
n=$(cat "$1" 2>/dev/null || echo 0)
n=$((n + 1))
echo "$n" > "$1"
score=$((20 + 20 * n))
printf '{"score":%d,"score_parts":{"prd_alignment":%d,"robustness":%d,"completeness":%d},"findings":[{"severity":"CRITICAL","technique":"DevilsAdvocate","flaw_pattern":"RisingFixtureFlaw","critique":"c","proposal":"p","category":"1006"}]}' "$score" "$score" "$score" "$score"
