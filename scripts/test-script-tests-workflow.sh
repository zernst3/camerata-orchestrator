#!/usr/bin/env bash
# Text and behaviour test for .github/workflows/script-tests.yml, the "Script tests" workflow that runs
# every scripts/test-*.sh on each pull request to main and after each merge (2026-12-21).
#
# The workflow splits the tests over jobs. This test proves the split leaves none out:
#   - it builds a folder holding a stand-in for EVERY real scripts/test-*.sh (plus one new, made-up test
#     name) and runs the real scripts/ci-script-tests.sh once per job, with that job's own
#     CI_SCRIPT_TEST_ONLY / CI_SCRIPT_TEST_SKIP, as the workflow sets them; each stand-in must have run
#     in exactly one job (so a new test falls into the job that skips names, never into none);
#   - every name a job lists is a real test; a job that skips a name is matched by a job that runs it.
# And it pins the rest of the file: the name and file name (the review gate finds it by file name), the
# triggers (pull_request to main, push to main, workflow_dispatch, nothing else, so a head gets one
# run), read only permissions, no secret and no environment, every action pinned to a full commit SHA,
# checkouts that keep no credentials, a time limit on every job that leaves the per test limit room,
# and the isolation job: ubuntu, installs the pin with scripts/ci-install-pinned-claude.sh from
# agent-build.yml before the test, and sets neither ISOLATION_STUB_ONLY nor ISOLATION_ANY_CLAUDE.
#
# It then runs itself on broken copies of the workflow (a test dropped from every job, a test run
# twice, a name that is no test, an unpinned action, a missing time limit, a stubbed isolation job)
# and each must be refused.
#
#   scripts/test-script-tests-workflow.sh              # checks .github/workflows/script-tests.yml
#   SCRIPT_TESTS_WORKFLOW=<file> scripts/test-script-tests-workflow.sh   # checks another copy
# YAML is read with ruby (on the Mac and both runners). Bash 3.2.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"
WF="${SCRIPT_TESTS_WORKFLOW:-$root/.github/workflows/script-tests.yml}"
command -v ruby > /dev/null 2>&1 || { echo "FAIL: no ruby to read the workflow" >&2; exit 1; }

check() { # <workflow file>: prints the failures, exits 1 if any
  ruby - "$1" "$root" <<'RUBY'
require 'yaml'
require 'tmpdir'
require 'open3'
wf_file, root = ARGV
$fails = []
def fail!(m) $fails << m end
doc = YAML.load_file(wf_file)
fail!("the workflow is not named exactly 'Script tests' (the review gate and the docs use that name)") unless doc['name'] == 'Script tests'

# triggers: exactly these three, one run per head
on = doc['on'] || doc[true]
fail!("triggers are #{on.keys.sort.inspect}, want pull_request, push and workflow_dispatch only") unless on.is_a?(Hash) && on.keys.sort == %w[pull_request push workflow_dispatch]
if on.is_a?(Hash)
  fail!("pull_request branches are #{on.dig('pull_request', 'branches').inspect}, want [main]") unless on.dig('pull_request', 'branches') == ['main']
  fail!("push branches are #{on.dig('push', 'branches').inspect}, want [main] (a branch with a pull request would get two runs per head)") unless on.dig('push', 'branches') == ['main']
end
fail!("permissions are #{doc['permissions'].inspect}, want contents: read only") unless doc['permissions'] == { 'contents' => 'read' }
tmo = doc.dig('env', 'CI_SCRIPT_TEST_TIMEOUT_SECS').to_s
fail!("env CI_SCRIPT_TEST_TIMEOUT_SECS is not a whole number") unless tmo =~ /\A[0-9]+\z/

jobs = doc['jobs']
fail!("no jobs") unless jobs.is_a?(Hash) && !jobs.empty?
jobs ||= {}
sha = /\A[^@\s]+@[0-9a-f]{40}( # v[0-9][0-9.]*)?\z/
jobs.each do |id, job|
  fail!("job #{id}: has an environment (it must run with no environment)") if job.key?('environment')
  fail!("job #{id}: has its own permissions") if job.key?('permissions')
  fail!("job #{id}: uses secrets") if job.to_s.include?('secrets.')
  fail!("job #{id}: no timeout-minutes") unless job['timeout-minutes'].is_a?(Integer)
  jt = (job.dig('env', 'CI_SCRIPT_TEST_TIMEOUT_SECS') || tmo).to_s
  if job['timeout-minutes'].is_a?(Integer) && jt =~ /\A[0-9]+\z/ && jt.to_i >= job['timeout-minutes'] * 60
    fail!("job #{id}: the per test limit #{jt} s is not below the job limit #{job['timeout-minutes']} min")
  end
  steps = Array(job['steps'])
  steps.each do |st|
    next unless st['uses']
    fail!("job #{id}: action #{st['uses']} is not pinned to a full commit SHA") unless st['uses'] =~ sha
    if st['uses'].start_with?('actions/checkout@')
      fail!("job #{id}: checkout without persist-credentials: false") unless st.dig('with', 'persist-credentials') == false
    end
  end
  fail!("job #{id}: no checkout") unless steps.any? { |st| st['uses'].to_s.start_with?('actions/checkout@') }
  fail!("job #{id}: does not run scripts/ci-script-tests.sh") unless steps.any? { |st| st['run'].to_s.include?('./scripts/ci-script-tests.sh') }
end

# the isolation job
iso = jobs['isolation']
if iso.nil?
  fail!("no job named isolation")
else
  fail!("isolation: runs on #{iso['runs-on'].inspect}, want ubuntu-latest") unless iso['runs-on'] == 'ubuntu-latest'
  runs = Array(iso['steps']).map { |st| st['run'].to_s }
  inst = runs.index { |r| r.include?('./scripts/ci-install-pinned-claude.sh') && r.include?('.github/workflows/agent-build.yml') }
  test = runs.index { |r| r.include?('./scripts/ci-script-tests.sh') }
  fail!("isolation: no step installs the pin of agent-build.yml with scripts/ci-install-pinned-claude.sh") if inst.nil?
  fail!("isolation: the install step does not come before the test step") if inst && test && inst > test
  if iso.dig('env', 'CI_SCRIPT_TEST_ONLY') != 'test-agent-build-isolation.sh'
    fail!("isolation: CI_SCRIPT_TEST_ONLY is #{iso.dig('env', 'CI_SCRIPT_TEST_ONLY').inspect}, want test-agent-build-isolation.sh")
  end
end
fail!("the workflow text sets ISOLATION_STUB_ONLY or ISOLATION_ANY_CLAUDE (the isolation test must run part B on the pin)") if File.read(wf_file) =~ /^[^#\n]*ISOLATION_(STUB_ONLY|ANY_CLAUDE)/

# the split: a stand-in for every real test and one new test, run through the real runner per job
real = Dir.glob(File.join(root, 'scripts', 'test-*.sh')).map { |f| File.basename(f) }.sort
fail!("no real scripts/test-*.sh found") if real.empty?
names = real + ['test-zz-a-test-added-later.sh']
jobs.each do |id, job|
  env = job['env'] || {}
  (env['CI_SCRIPT_TEST_ONLY'].to_s.split + env['CI_SCRIPT_TEST_SKIP'].to_s.split).each do |n|
    fail!("job #{id}: names #{n}, which is not a scripts/test-*.sh") unless real.include?(n)
  end
end
# A text-only broken copy has no need of the stand-in run (21 s); the copies that change the split do.
Dir.mktmpdir do |dir|
  break if ENV['TEXT_ONLY'] == '1'
  names.each do |n|
    File.write(File.join(dir, n), "#!/usr/bin/env bash\necho \"$(basename \"$0\") $JOB_ID\" >> \"$RAN_LOG\"\nexit 0\n")
  end
  ran_log = File.join(dir, '..ran')
  ran_log = File.join(Dir.mktmpdir, 'ran')
  File.write(ran_log, '')
  jobs.each do |id, job|
    env = job['env'] || {}
    only = env['CI_SCRIPT_TEST_ONLY'].to_s
    skip = env['CI_SCRIPT_TEST_SKIP'].to_s
    e = { 'JOB_ID' => id, 'RAN_LOG' => ran_log, 'GITHUB_ACTIONS' => '', 'CI_SCRIPT_TEST_ONLY' => only, 'CI_SCRIPT_TEST_SKIP' => skip,
          'CI_SCRIPT_TEST_TIMEOUT_SECS' => '60' }
    out, st = Open3.capture2e(e, 'bash', File.join(root, 'scripts', 'ci-script-tests.sh'), dir, stdin_data: '')
    fail!("job #{id}: scripts/ci-script-tests.sh failed on the stand-ins: #{out.lines.last(3).join.strip}") unless st.success?
  end
  lines = File.read(ran_log).lines.map(&:split)
  names.each do |n|
    where = lines.select { |l| l[0] == n }.map { |l| l[1] }
    fail!("#{n} runs in #{where.length} jobs (#{where.inspect}), want exactly one") unless where.length == 1
  end
  added = lines.select { |l| l[0] == 'test-zz-a-test-added-later.sh' }.map { |l| l[1] }
  fail!("a test added later runs in #{added.inspect}, want the job script-tests (the one that skips names)") unless added == ['script-tests']
end

if $fails.empty?
  puts "ok: #{File.basename(wf_file)}"
else
  $fails.each { |m| $stderr.puts "FAIL: #{m}" }
  exit 1
end
RUBY
}

check "$WF"

# Broken copies must be refused.
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
refused=0
mutant() { # <label> <sed expression> <1 when the copy is refused by the text checks alone>: a copy of the workflow with the edit applied
  sed -e "$2" "$WF" > "$T/m.yml"
  if cmp -s "$WF" "$T/m.yml"; then echo "FAIL: the mutant '$1' changed nothing (the workflow text moved; update this test)" >&2; exit 1; fi
  if TEXT_ONLY="$3" check "$T/m.yml" > "$T/m.out" 2>&1; then
    echo "FAIL: the mutant '$1' was accepted" >&2; cat "$T/m.out" >&2; exit 1
  fi
  refused=$((refused + 1))
}
mutant "a test dropped from every job (the merge gate test is skipped nowhere and run nowhere)" 's/test-agent-merge-gate.sh"$/test-gone.sh"/' 0
mutant "the isolation test skipped in the main job but run nowhere" 's/CI_SCRIPT_TEST_ONLY: "test-agent-build-isolation.sh"/CI_SCRIPT_TEST_ONLY: "test-agent-build-cache.sh"/' 0
mutant "a test run twice (the main job skips nothing)" 's/CI_SCRIPT_TEST_SKIP: .*/CI_SCRIPT_TEST_SKIP: "test-agent-review.sh test-agent-build-isolation.sh"/' 0
mutant "a name that is no test" 's/CI_SCRIPT_TEST_ONLY: "test-agent-review.sh"/CI_SCRIPT_TEST_ONLY: "test-agent-reveiw.sh"/' 1
mutant "an unpinned action" 's/actions\/checkout@11d5960a326750d5838078e36cf38b85af677262 # v4.4.0/actions\/checkout@v4/' 1
mutant "a checkout that keeps credentials" 's/persist-credentials: false/persist-credentials: true/' 1
mutant "no time limit on a job" '/^    timeout-minutes: 30$/d' 1
mutant "a pull_request trigger on every branch" 's/branches: \[main\]/branches: [main, "feat\/**"]/' 1
mutant "a push trigger on every branch" 's/^  push:$/  push:\n    branches-ignore: [x]\n  pull_request_target:/' 1
mutant "a workflow with another name" 's/^name: Script tests$/name: Script tests (all)/' 1
mutant "the isolation test stubbed" 's/CI_SCRIPT_TEST_ONLY: "test-agent-build-isolation.sh"/CI_SCRIPT_TEST_ONLY: "test-agent-build-isolation.sh"\n      ISOLATION_STUB_ONLY: "1"/' 1
mutant "the isolation job without the install" 's#./scripts/ci-install-pinned-claude.sh#./scripts/true.sh#' 1
mutant "write permission" 's/  contents: read/  contents: write/' 1
mutant "the isolation job on macOS" '/isolation:/,/steps:/s/runs-on: ubuntu-latest/runs-on: macos-latest/' 1
echo "ok: $refused broken copies refused"
