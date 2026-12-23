#!/usr/bin/env bash
# The heavy check workflows share the account's runner pool (#1569). Every hosted job of the account
# draws on one pool of 20 concurrent jobs (GitHub Free), so a burst of pushes must leave room for the
# control jobs (the autopilot pass, the merge gate, reviews, statuses). This test reads ci.yml and,
# script-tests.yml (always on main, since 2026-12-21) and, where the branch has them, ui-checks.yml and
# red-first.yml, and checks:
#
#   - every job has a job-level concurrency group with `queue: max` (jobs wait in the group, none is
#     cancelled by a newer one) and never `cancel-in-progress`;
#   - with the repository variable RUNNER_LANES set to `on`, every group is a lane: `lane-<class>-ci-<1..4>`, `lane-<class>-ui` or
#     `lane-small`, where the class is `auto` for a workflow_dispatch (agents, hand runs) and for a
#     push to feat/gate-* (the merge gate's own CI run) and `people` for every other push and every
#     pull request. A lane runs one job at a time;
#   - at most 11 lanes in all, so the check workflows hold at most 11 jobs at once. With the agent
#     builds (MAX_BUILDS, 4) and the cache warm (1) that is 16 of 20: 4 always left for control jobs;
#   - one run of CI holds at most 4 lanes, every other workflow 1; one push or pull request at most 6;
#   - pushes and pull requests never use an `auto` lane, dispatches and gate pushes never a `people`
#     lane (lane-small is shared; no workflow with a lane-small job runs on feat/gate-*), so a burst of
#     pushes cannot stall the gate's CI run behind it;
#   - with RUNNER_LANES unset or anything but `on` (the default) every job gets a group of its own
#     (the run id, the job id written out and its matrix value): no shared bound, the behaviour
#     before #1569. `github.job` and `strategy.job-index` are empty there (so a group built from
#     them made every job of a run wait for the one before), so the evaluator does not offer them;
#   - the test suite is split into 2 partitions where #942's fix is in the tree
#     (crates/server/src/jobs/end_hold.rs: the app scan job reads its end only after the run's lock
#     is free), 4 where it is not (main until it arrives: 2 larger partitions expose that race).
#     The matrix is 1..N and NEXTEST_PARTITIONS is N. Once the fix reaches main this check asks for 2.
#
# The groups are evaluated, not grepped: a small evaluator for the expression forms the workflows use
# (literals, contexts, ==, !=, <=, >=, <, >, !, &&, || with GitHub's truthiness, format(),
# startsWith()) runs each group for every kind of run (event and ref), several RUNNER_LANES values
# and every matrix entry. An expression it cannot
# read fails the test. YAML is read with ruby (on the Mac and the macOS runner).
#
# WORKFLOW_DIR (default: this repository's .github/workflows) lets a test point it at a folder;
# EXPECT_PARTITIONS (default: 2 or 4, as above) sets the partition count it asks for.
# Kept to bash 3.2.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
dir="${WORKFLOW_DIR:-$here/.github/workflows}"
if [ -z "${EXPECT_PARTITIONS:-}" ]; then
  if [ -f "$here/crates/server/src/jobs/end_hold.rs" ]; then EXPECT_PARTITIONS=2; else EXPECT_PARTITIONS=4; fi
fi
export EXPECT_PARTITIONS
command -v ruby > /dev/null 2>&1 || { echo "FAIL: no ruby to read the workflows" >&2; exit 1; }
# The agent builds' cap: the autopilot's default MAX_BUILDS where the branch has the autopilot
# (main), else 4, the value it ships with. A repository variable AUTOPILOT_MAX_BUILDS overrides it
# at run time, which a test cannot read; docs/PIPELINE_MODES.md says to keep the two in step.
builds=4
ap="$here/scripts/agent-autopilot.sh"
if [ -f "$ap" ]; then
  builds="$(sed -n 's/^MAX_BUILDS="\${MAX_BUILDS:-\([0-9][0-9]*\)}"$/\1/p' "$ap")"
  [ -n "$builds" ] || { echo "FAIL: no MAX_BUILDS default in scripts/agent-autopilot.sh" >&2; exit 1; }
fi
export RUNNER_POOL_BUILDS="$builds"

ruby - "$dir" <<'RUBY'
require 'yaml'
dir = ARGV[0]
$fails = []
def fail!(m) $fails << m end

# --- a GitHub expression evaluator for the forms the workflows use ---
class Expr
  def initialize(src, ctx) @t = tokenize(src); @i = 0; @ctx = ctx end
  def tokenize(s)
    toks = []; i = 0
    while i < s.length
      c = s[i]
      if c =~ /\s/ then i += 1
      elsif c == "'"
        j = i + 1; str = ''
        loop do
          raise "unterminated string in #{s}" if j >= s.length
          if s[j] == "'" && s[j + 1] == "'" then str << "'"; j += 2
          elsif s[j] == "'" then break
          else str << s[j]; j += 1 end
        end
        toks << [:str, str]; i = j + 1
      elsif s[i, 2] =~ /\A(&&|\|\||==|!=|<=|>=)\z/ then toks << [:op, s[i, 2]]; i += 2
      elsif '<>!(),'.include?(c) then toks << [:op, c]; i += 1
      elsif c =~ /[0-9]/ then m = s[i..-1][/\A[0-9]+/]; toks << [:num, m.to_i]; i += m.length
      elsif c =~ /[A-Za-z_]/ then m = s[i..-1][/\A[A-Za-z_][A-Za-z0-9_.-]*/]; toks << [:id, m]; i += m.length
      else raise "unexpected '#{c}' in #{s}" end
    end
    toks
  end
  def peek() @t[@i] end
  def take(v = nil)
    tok = @t[@i]; raise "expected #{v}" if v && (tok.nil? || tok[1] != v)
    @i += 1; tok
  end
  def truthy(v) !(v.nil? || v == false || v == '' || v == 0) end
  def run() v = orx; raise "trailing tokens" if @i < @t.length; v end
  def orx() v = andx; while peek && peek[1] == '||'; take; r = andx; v = truthy(v) ? v : r end; v end
  def andx() v = cmp; while peek && peek[1] == '&&'; take; r = cmp; v = truthy(v) ? r : v end; v end
  def norm(v) v.is_a?(String) ? (v =~ /\A[0-9]+\z/ ? v.to_i : v.downcase) : v end
  def cmp
    v = unary
    while peek && %w[== != <= >= < >].include?(peek[1])
      op = take[1]; r = unary; a = norm(v); b = norm(r)
      v = case op
          when '==' then a == b
          when '!=' then a != b
          else
            raise "compare #{a.inspect} #{op} #{b.inspect}" unless a.is_a?(Integer) && b.is_a?(Integer)
            a.send(op, b)
          end
    end
    v
  end
  def unary() if peek && peek[1] == '!' then take; !truthy(unary) else prim end end
  def prim
    tok = take
    case tok[0]
    when :str, :num then tok[1]
    when :op
      raise "unexpected #{tok[1]}" unless tok[1] == '('
      v = orx; take(')'); v
    when :id
      if peek && peek[1] == '('
        raise "unknown function #{tok[1]}" unless %w[format startsWith].include?(tok[1])
        take('('); args = [orx]
        while peek && peek[1] == ','; take; args << orx end
        take(')')
        if tok[1] == 'startsWith'
          raise "startsWith takes 2 arguments" unless args.length == 2
          args[0].to_s.downcase.start_with?(args[1].to_s.downcase)
        else
          f = args.shift.to_s
          f.gsub(/\{(\d+)\}/) { args[$1.to_i].to_s }
        end
      else
        if tok[1] == 'true' then true elsif tok[1] == 'false' then false
        else
          raise "unknown context #{tok[1]}" unless @ctx.key?(tok[1])
          @ctx[tok[1]]
        end
      end
    end
  end
end
def interp(str, ctx)
  str.to_s.gsub(/\$\{\{(.*?)\}\}/m) { Expr.new($1, ctx).run.to_s }
end

# The evaluator's self-check: GitHub's truthiness (an empty string is false), case-insensitive
# string equality and format(). An evaluator that got these wrong could pass a group that misroutes.
{ "'' && 'a' || 'b'" => 'b', "'OFF' == 'off'" => true, "format('x-{0}-{1}', 'a', 2)" => 'x-a-2',
  "1 == 1 && '3' || '4'" => '3', "2 == 1 && '3' || '4'" => '4', "!('a' == 'b')" => true,
  "startsWith('refs/heads/feat/gate-9', 'refs/heads/feat/gate-')" => true,
  "startsWith('refs/heads/feat/gatex', 'refs/heads/feat/gate-')" => false,
  "startsWith('Refs/Heads/Feat/Gate-1', 'refs/heads/feat/gate-')" => true }.each do |src, want|
  got = Expr.new(src, {}).run
  fail!("the evaluator reads #{src} as #{got.inspect}, not #{want.inspect}") unless got == want
end

# --- the workflows ---
files = %w[ci.yml ui-checks.yml script-tests.yml red-first.yml]
wf = {}
# ci.yml and script-tests.yml must be there; the other two are checked where the branch has them.
files.each do |f|
  p = File.join(dir, f)
  unless File.file?(p)
    fail!("#{f} is missing") if f == 'ci.yml' || f == 'script-tests.yml'
    next
  end
  wf[f] = YAML.load_file(p)
end

# The runs a workflow can get, as GitHub sets the event and the ref. A push to feat/gate-* is the
# merge gate's own CI run (agent-merge-gate.yml waits on it), so it is classed with the dispatches;
# it is tried only on a workflow whose push trigger takes that branch.
GATE_REF = 'refs/heads/feat/gate-1576'
KINDS = [
  ['push', 'refs/heads/claude/some-branch', 'people'],
  ['push', 'refs/heads/feat/audit-report-export', 'people'],
  ['push', GATE_REF, 'auto'],
  ['pull_request', 'refs/pull/1/merge', 'people'],
  ['workflow_dispatch', 'refs/heads/agent/some-build', 'auto'],
]
def pushes_branch?(doc, ref)
  on = doc['on'] || doc[true]
  push = on.is_a?(Hash) ? on['push'] : nil
  return false unless push.is_a?(Hash)
  br = ref.sub('refs/heads/', '')
  Array(push['branches']).any? { |pat| File.fnmatch(pat.to_s, br) }
end
POOL = 20; BUILDS = Integer(ENV.fetch('RUNNER_POOL_BUILDS')); WARM = 1; RESERVE = 4
lane_re = /\A(lane-(people|auto)-(ci-[1-4]|ui)|lane-small)\z/
all_lanes = {}
per_run = Hash.new { |h, k| h[k] = {} } # [file, event, ref] => {lane => true}
$off_all = {}                            # group with lanes off => {[file, job, index, run] => true}

def matrix_entries(job)
  m = job.is_a?(Hash) && job['strategy'].is_a?(Hash) ? job['strategy']['matrix'] : nil
  return [{}] unless m.is_a?(Hash)
  keys = m.keys - %w[include exclude]
  combos = [{}]
  keys.each { |k| combos = combos.flat_map { |c| Array(m[k]).map { |v| c.merge(k => v) } } }
  combos = [] if keys.empty?
  Array(m['include']).each { |inc| combos << inc }
  combos.empty? ? [{}] : combos
end

wf.each do |f, doc|
  jobs = doc.is_a?(Hash) ? doc['jobs'] : nil
  unless jobs.is_a?(Hash) && !jobs.empty? then fail!("#{f}: no jobs"); next end
  jobs.each do |jid, job|
    c = job.is_a?(Hash) ? job['concurrency'] : nil
    unless c.is_a?(Hash) && c['group'].is_a?(String)
      fail!("#{f} job #{jid}: no job-level concurrency group (it would take a runner outside the lanes)"); next
    end
    fail!("#{f} job #{jid}: concurrency without queue: max (a newer job would cancel a waiting one)") unless c['queue'] == 'max'
    fail!("#{f} job #{jid}: cancel-in-progress in the job's concurrency") if c.key?('cancel-in-progress') && c['cancel-in-progress'] != false
    entries = matrix_entries(job)
    kinds = KINDS.select { |ev, ref, _| ref != GATE_REF || pushes_branch?(doc, ref) }
    entries.each_with_index do |entry, idx|
      kinds.each do |ev, ref, want|
        [['on', 'lane'], ['ON', 'lane'], ['', 'off'], ['off', 'off'], ['true', 'off']].each do |val, mode|
          [101, 202].each do |run_id|
            # Only what GitHub sets when it evaluates a job's concurrency group. `github.job` and
            # `strategy.job-index` are not among them: on the first runs of #1569 a group built from
            # them was the same for every job of a run, which then ran one job at a time.
            ctx = { 'github.event_name' => ev, 'github.ref' => ref, 'github.run_id' => run_id, 'vars.RUNNER_LANES' => val }
            entry.each { |k, v| ctx["matrix.#{k}"] = v }
            begin
              g = interp(c['group'], ctx)
            rescue => e
              fail!("#{f} job #{jid}: group not readable (#{e.message})"); next
            end
            if mode == 'lane'
              if g !~ lane_re
                fail!("#{f} job #{jid} (#{ev} #{entry.inspect}): group '#{g}' is not a lane"); next
              end
              cls = g[/\Alane-(people|auto)-/, 1]
              fail!("#{f} job #{jid}: a #{ev} run on #{ref} takes the #{cls} lane #{g}") if cls && cls != want
              all_lanes[g] = true
              per_run[[f, ev, ref]][g] = true
            else
              fail!("#{f} job #{jid}: RUNNER_LANES='#{val}' gives the lane #{g}; lanes are only for `on`") if g.start_with?('lane-')
              ($off_all[g] ||= {})[[f, jid, idx, run_id]] = true
            end
          end
        end
      end
    end
  end
end
# with RUNNER_LANES not on no two jobs, matrix entries or runs share a group
$off_all.each do |g, owners|
  fail!("RUNNER_LANES not on: the group #{g} is shared by #{owners.keys.inspect}") if owners.length > 1
end

n = all_lanes.length
fail!("the check workflows use #{n} lanes; at most 11 (#{all_lanes.keys.sort.join(' ')})") if n > 11
left = POOL - n - BUILDS - WARM
fail!("#{POOL} - #{n} lanes - #{BUILDS} builds - #{WARM} cache warm leaves #{left} jobs for control jobs, fewer than #{RESERVE}") if left < RESERVE
per_run.each do |(f, ev, ref), lanes|
  cap = f == 'ci.yml' ? 4 : 1
  fail!("one #{ev} run of #{f} on #{ref} can hold #{lanes.length} lanes, more than #{cap}") if lanes.length > cap
end
# A push and its pull request start CI, UI checks, Script tests and Red first; the lanes they can hold
# together (a lane shared by two of them still holds one job).
push_lanes = files.flat_map do |f|
  [['push', 'refs/heads/claude/some-branch'], ['pull_request', 'refs/pull/1/merge']].flat_map { |k| per_run.fetch([f, *k], {}).keys }
end.uniq.length
fail!("one push with its pull request can hold #{push_lanes} lanes, more than 6") if push_lanes > 6

# the test suite: EXPECT_PARTITIONS partitions, the matrix and NEXTEST_PARTITIONS agree
want = Integer(ENV.fetch('EXPECT_PARTITIONS'))
ci = wf['ci.yml']
if ci
  parts = ci.dig('jobs', 'test', 'strategy', 'matrix', 'partition')
  envp = ci.dig('env', 'NEXTEST_PARTITIONS')
  fail!("ci.yml: the test matrix is #{parts.inspect}, not #{(1..want).to_a.inspect}") unless parts == (1..want).to_a
  fail!("ci.yml: NEXTEST_PARTITIONS is #{envp.inspect}, not the matrix length #{want}") unless envp.to_s == want.to_s
end

if $fails.empty?
  puts "ok: #{n} lanes; #{POOL} - #{n} - #{BUILDS} builds - #{WARM} cache warm leaves #{left} for control jobs"
  puts "ok: one CI run holds at most 4 lanes, one push at most #{push_lanes}; pushes and dispatches never share a CI or UI lane; a gate branch push takes the auto lanes"
  puts "ok: RUNNER_LANES unset or not on gives every job a group of its own (no lanes); the suite runs in #{want} partitions"
else
  $fails.each { |m| $stderr.puts "FAIL: #{m}" }
  exit 1
end
RUBY
echo "all runner pool tests passed"
