# Test fixture critic: a finding with the reserved technique System.
cat > /dev/null
printf '{"score":90,"score_parts":{"prd_alignment":90,"robustness":90,"completeness":90},"findings":[{"severity":"MINOR","technique":"System","flaw_pattern":"FakeSystem","critique":"c","proposal":"p"}]}'
