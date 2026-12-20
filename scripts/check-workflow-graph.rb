#!/usr/bin/env ruby
# Cheap graph checks over one GitHub workflow file (#1458). A YAML parse accepts a workflow that
# GitHub then refuses or runs wrong, so this reads the file as a graph and reports, one per line:
#   - a `needs:` entry that names no job of the file (and a job that needs itself);
#   - `needs.<job>...` used in a job that does not list <job> in its own `needs:`;
#   - `needs.<job>.outputs.<name>` where <job> declares no output <name>;
#   - `steps.<id>...` where no step of the same job has that id;
#   - an expression context that does not exist (only github, env, vars, job, jobs, steps, runner,
#     secrets, strategy, matrix, needs, inputs and the functions GitHub defines), `matrix.` in a job
#     with no strategy.matrix, `inputs.<name>` that no trigger declares;
#   - a bad expression: an unclosed `${{`, an unclosed quote, unbalanced parentheses, a missing or
#     doubled operand or operator, an empty expression.
# Usage: check-workflow-graph.rb FILE. Exit 0 when clean, 1 with the findings on stderr, 2 on a file
# that does not parse. It is not actionlint: it knows no per-field context rules and no shell; it
# catches the cheap breakages a parse cannot. Kept to ruby's standard library.
require 'yaml'

CONTEXTS = %w[github env vars job jobs steps runner secrets strategy matrix needs inputs].freeze
FUNCTIONS = %w[contains startsWith endsWith format join toJSON fromJSON hashFiles success always cancelled failure].freeze
LITERALS = %w[true false null].freeze

# The tokens of one expression; returns [tokens, error].
def tokenize(expr)
  tokens = []
  s = expr.dup
  until s.empty?
    s = s.sub(/\A\s+/, '')
    break if s.empty?
    case s
    when /\A'(?:[^']|'')*'/ then tokens << [:str, $&]
    when /\A\d+(?:\.\d+)?/ then tokens << [:str, $&]
    when /\A[A-Za-z_][\w-]*(?:\.(?:[\w*-]+))*(?:\[[^\]]*\])?/ then tokens << [:id, $&]
    when /\A(?:==|!=|<=|>=|&&|\|\|)/ then tokens << [:op, $&]
    when /\A[<>]/ then tokens << [:op, $&]
    when /\A!/ then tokens << [:not, $&]
    when /\A\(/ then tokens << [:lp, $&]
    when /\A\)/ then tokens << [:rp, $&]
    when /\A,/ then tokens << [:comma, $&]
    else return [tokens, "unexpected text near `#{s[0, 12]}`"]
    end
    s = s[tokens.last[1].length..]
  end
  [tokens, nil]
end

# A small recursive-descent check of the shape: or := and ('||' and)*, and := cmp ('&&' cmp)*,
# cmp := unary (op unary)*, unary := '!'* primary, primary := literal | id | id '(' args ')' | '(' or ')'.
class Shape
  attr_reader :error, :ids

  def initialize(tokens)
    @t = tokens
    @i = 0
    @error = nil
    @ids = []
  end

  def run
    if @t.empty?
      @error = 'empty expression'
      return false
    end
    expr
    @error = "unexpected `#{@t[@i][1]}`" if @error.nil? && @i < @t.length
    @error.nil?
  end

  private

  def peek = @t[@i]

  def fail_with(msg)
    @error ||= msg
  end

  def expr
    cmp
    while !@error && (peek && peek[0] == :op)
      @i += 1
      cmp
    end
  end

  def cmp
    unary
  end

  def unary
    while peek && peek[0] == :not
      @i += 1
    end
    primary
  end

  def primary
    tok = peek
    return fail_with('an operand is missing') if tok.nil?
    case tok[0]
    when :str
      @i += 1
    when :id
      @i += 1
      name = tok[1]
      if peek && peek[0] == :lp
        base = name
        fail_with("unknown function `#{base}`") unless FUNCTIONS.include?(base)
        @i += 1
        unless peek && peek[0] == :rp
          loop do
            expr
            break if @error
            if peek && peek[0] == :comma
              @i += 1
              next
            end
            break
          end
        end
        if @error.nil?
          if peek && peek[0] == :rp then @i += 1 else fail_with('a parenthesis is not closed') end
        end
      else
        @ids << name unless LITERALS.include?(name)
      end
    when :lp
      @i += 1
      expr
      if @error.nil?
        if peek && peek[0] == :rp then @i += 1 else fail_with('a parenthesis is not closed') end
      end
    else
      fail_with("an operand is missing before `#{tok[1]}`")
    end
  end
end

# Every expression of a string: the bodies of ${{ ... }}; for an `if` key the whole string when it
# has no ${{ }}. Returns [expressions, errors].
def expressions(str, is_if)
  exprs = []
  errs = []
  rest = str
  found = false
  while (i = rest.index('${{'))
    found = true
    j = rest.index('}}', i + 3)
    if j.nil?
      errs << 'a `${{` is never closed'
      rest = ''
      break
    end
    exprs << rest[(i + 3)...j]
    rest = rest[(j + 2)..]
  end
  exprs << str if is_if && !found && !str.strip.empty?
  [exprs, errs]
end

# [[string, is_if]] for every string under node
def strings_in(node, key = nil, out = [])
  case node
  when String then out << [node, %w[if].include?(key)]
  when Hash then node.each { |k, v| strings_in(v, k.to_s, out) }
  when Array then node.each { |v| strings_in(v, key, out) }
  end
  out
end

def needs_of(job)
  n = job['needs']
  n.is_a?(Array) ? n.map(&:to_s) : (n.nil? ? [] : [n.to_s])
end

def declared_inputs(doc)
  on = doc.key?(true) ? doc[true] : doc['on']
  names = []
  if on.is_a?(Hash)
    %w[workflow_dispatch workflow_call].each do |ev|
      conf = on[ev]
      next unless conf.is_a?(Hash) && conf['inputs'].is_a?(Hash)
      names.concat(conf['inputs'].keys.map(&:to_s))
    end
  end
  names
end

def check(path)
  begin
    doc = YAML.load_file(path)
  rescue StandardError, SyntaxError => e
    warn "#{path}: does not parse: #{e.message.lines.first}"
    exit 2
  end
  findings = []
  unless doc.is_a?(Hash) && doc['jobs'].is_a?(Hash)
    findings << 'no jobs: map'
    return findings
  end
  jobs = doc['jobs']
  inputs = declared_inputs(doc)
  jobs.each do |jid, job|
    next findings << "job `#{jid}` is not a map" unless job.is_a?(Hash)
    needs = needs_of(job)
    needs.each do |n|
      findings << "job `#{jid}` needs `#{n}`, which is not a job of this file" unless jobs.key?(n)
      findings << "job `#{jid}` needs itself" if n == jid.to_s
    end
    step_ids = (job['steps'].is_a?(Array) ? job['steps'] : []).map { |s| s.is_a?(Hash) ? s['id'].to_s : '' }.reject(&:empty?)
    has_matrix = job['strategy'].is_a?(Hash) && job['strategy'].key?('matrix')
    strings_in(job).each do |str, is_if|
      exprs, errs = expressions(str, is_if)
      errs.each { |e| findings << "job `#{jid}`: #{e}" }
      exprs.each do |ex|
        tokens, err = tokenize(ex)
        shape = Shape.new(tokens)
        if err
          findings << "job `#{jid}`: bad expression `#{ex.strip}`: #{err}"
          next
        end
        unless shape.run
          findings << "job `#{jid}`: bad expression `#{ex.strip}`: #{shape.error}"
          next
        end
        shape.ids.each do |id|
          parts = id.sub(/\[.*\z/, '').split('.')
          ctx = parts[0]
          unless CONTEXTS.include?(ctx)
            findings << "job `#{jid}`: unknown context `#{ctx}` in `#{ex.strip}`"
            next
          end
          case ctx
          when 'needs'
            dep = parts[1]
            next if dep.nil?
            if !jobs.key?(dep)
              findings << "job `#{jid}`: `needs.#{dep}` names no job of this file"
            elsif !needs.include?(dep)
              findings << "job `#{jid}`: uses `needs.#{dep}` but does not list `#{dep}` in its needs"
            elsif parts[2] == 'outputs' && parts[3] && parts[3] != '*'
              outs = jobs[dep].is_a?(Hash) && jobs[dep]['outputs'].is_a?(Hash) ? jobs[dep]['outputs'].keys.map(&:to_s) : []
              findings << "job `#{jid}`: `needs.#{dep}.outputs.#{parts[3]}` is not an output of job `#{dep}`" unless outs.include?(parts[3])
            end
          when 'steps'
            sid = parts[1]
            findings << "job `#{jid}`: `steps.#{sid}` names no step id of this job" if sid && !step_ids.include?(sid)
          when 'matrix'
            findings << "job `#{jid}`: uses `matrix.` but has no strategy.matrix" unless has_matrix
          when 'inputs'
            nm = parts[1]
            findings << "job `#{jid}`: `inputs.#{nm}` is declared by no trigger" if nm && !inputs.include?(nm)
          end
        end
      end
    end
  end
  findings
end

if ARGV.length != 1
  warn 'usage: check-workflow-graph.rb FILE'
  exit 2
end
findings = check(ARGV[0])
unless findings.empty?
  findings.each { |f| warn "#{File.basename(ARGV[0])}: #{f}" }
  exit 1
end
