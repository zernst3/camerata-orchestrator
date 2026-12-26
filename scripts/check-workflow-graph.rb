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
# GitHub's own list of expression functions (docs: "Evaluate expressions in workflows and actions"),
# lower case because names are case insensitive: [min arguments, max arguments or nil for no limit].
FUNCTIONS = {
  'contains' => [2, 2], 'startswith' => [2, 2], 'endswith' => [2, 2],
  'format' => [1, nil], 'join' => [1, 2], 'tojson' => [1, 1], 'fromjson' => [1, 1],
  'hashfiles' => [1, nil],
  'success' => [0, 0], 'always' => [0, 0], 'cancelled' => [0, 0], 'failure' => [0, 0]
}.freeze
LITERALS = %w[true false null nan infinity].freeze

# The tokens of one expression; returns [tokens, error]. GitHub's literals: null, true, false, numbers
# (decimal, hex, exponent, Infinity, NaN) and 'single quoted' strings with '' for a quote. Punctuation:
# ( ) [ ] . , ! < <= > >= == != && ||. A minus is part of a number, never an operator.
def tokenize(expr)
  tokens = []
  s = expr.dup
  until s.empty?
    s = s.sub(/\A\s+/, '')
    break if s.empty?
    after_dot = !tokens.empty? && tokens.last[0] == :dot
    if after_dot && (m = s.match(/\A[\w-]+/))
      # a property name after a dot may be any word, even one that starts with a digit (commits.0)
      tokens << [:id, m[0]]
    elsif (m = s.match(/\A'(?:[^']|'')*'/))
      tokens << [:str, m[0]]
    elsif (m = s.match(/\A-?(?:0[xX][0-9a-fA-F]+|\d+(?:\.\d+)?(?:[eE][+-]?\d+)?)(?![\w.])/)) ||
          (m = s.match(/\A-?(?:Infinity|NaN)(?![\w-])/))
      tokens << [:num, m[0]]
    elsif (m = s.match(/\A[A-Za-z_][\w-]*/))
      tokens << [:id, m[0]]
    elsif (m = s.match(/\A(?:==|!=|<=|>=|&&|\|\||[<>])/))
      tokens << [:op, m[0]]
    elsif (m = s.match(/\A(?:!|\(|\)|\[|\]|,)/))
      kind = { '!' => :not, '(' => :lp, ')' => :rp, '[' => :lb, ']' => :rb, ',' => :comma }[m[0]]
      tokens << [kind, m[0]]
    elsif (m = s.match(/\A\.\*/))
      tokens << [:star, m[0]]
    elsif (m = s.match(/\A\./))
      tokens << [:dot, m[0]]
    else
      return [tokens, "unexpected text near `#{s[0, 12]}`"]
    end
    s = s[m[0].length..]
  end
  [tokens, nil]
end

# A recursive-descent check of GitHub's expression grammar:
#   or := and ('||' and)*      and := cmp ('&&' cmp)*      cmp := unary (('=='|'!='|'<'|'<='|'>'|'>=') unary)*
#   unary := '!'* postfix      postfix := primary ('.' name | '.*' | '[' or ']')*
#   primary := literal | name | name '(' [or (',' or)*] ')' | '(' or ')'
# `.ids` collects the dotted path of every context reference (steps.s.outputs.mode); a path stops at a
# call, a `.*` or a computed index, and a `['name']` index with a string literal reads as `.name`.
# The comparison operators and `&&` and `||` are all folded in `expr`; the shape is what is checked.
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
    unary
    while !@error && peek && peek[0] == :op
      @i += 1
      unary
    end
  end

  def unary
    @i += 1 while peek && peek[0] == :not
    postfix
  end

  def postfix
    path = primary
    return if @error
    while peek && %i[dot star lb].include?(peek[0])
      case peek[0]
      when :dot
        @i += 1
        name = peek
        return fail_with('a property name is missing after `.`') unless name && name[0] == :id
        @i += 1
        path << name[1] if path
      when :star
        @i += 1
        path = nil
      when :lb
        @i += 1
        idx = peek
        if idx && idx[0] == :str && @t[@i + 1] && @t[@i + 1][0] == :rb
          path << idx[1][1..-2].gsub("''", "'") if path
          @i += 1
        else
          expr
          path = nil
        end
        return if @error
        if peek && peek[0] == :rb then @i += 1 else return fail_with('a bracket is not closed') end
      end
    end
    @ids << path.join('.') if path && !path.empty?
  end

  # Returns the start of a reference path (an array), or nil for anything else.
  def primary
    tok = peek
    return fail_with('an operand is missing') && nil if tok.nil?
    case tok[0]
    when :str, :num
      @i += 1
      nil
    when :id
      @i += 1
      name = tok[1]
      if peek && peek[0] == :lp
        call(name)
        nil
      elsif LITERALS.include?(name.downcase)
        nil
      else
        [name]
      end
    when :lp
      @i += 1
      expr
      if @error.nil?
        if peek && peek[0] == :rp then @i += 1 else fail_with('a parenthesis is not closed') end
      end
      nil
    else
      fail_with("an operand is missing before `#{tok[1]}`")
      nil
    end
  end

  def call(name)
    spec = FUNCTIONS[name.downcase]
    return fail_with("unknown function `#{name}`") unless spec
    @i += 1
    count = 0
    unless peek && peek[0] == :rp
      loop do
        expr
        return if @error
        count += 1
        if peek && peek[0] == :comma
          @i += 1
          next
        end
        break
      end
    end
    return fail_with('a parenthesis is not closed') unless peek && peek[0] == :rp
    @i += 1
    min, max = spec
    return fail_with("`#{name}` takes #{max.nil? ? "at least #{min}" : (min == max ? min : "#{min} to #{max}")} argument(s), not #{count}") if count < min || (max && count > max)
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
  if is_if && found
    outside = str.gsub(/\$\{\{.*?\}\}/m, '').strip
    unless outside.empty?
      errs << "an `if:` has text outside its `${{ }}` (`#{outside[0, 40]}`): GitHub reads the whole value as text, which is always true"
    end
  end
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
          ctx = parts[0].downcase
          unless CONTEXTS.include?(ctx)
            findings << "job `#{jid}`: unknown context `#{ctx}` in `#{ex.strip}`"
            next
          end
          case ctx
          when 'needs'
            dep_raw = parts[1]
            next if dep_raw.nil?
            # property names are not case sensitive in expressions (GitHub's docs), so compare lower case
            dep = jobs.keys.map(&:to_s).find { |k| k.downcase == dep_raw.downcase }
            if dep.nil?
              findings << "job `#{jid}`: `needs.#{dep_raw}` names no job of this file"
            elsif needs.none? { |n| n.downcase == dep_raw.downcase }
              findings << "job `#{jid}`: uses `needs.#{dep_raw}` but does not list `#{dep_raw}` in its needs"
            elsif parts[2] && parts[2].downcase == 'outputs' && parts[3] && parts[3] != '*'
              outs = jobs[dep].is_a?(Hash) && jobs[dep]['outputs'].is_a?(Hash) ? jobs[dep]['outputs'].keys.map { |k| k.to_s.downcase } : []
              findings << "job `#{jid}`: `needs.#{dep_raw}.outputs.#{parts[3]}` is not an output of job `#{dep}`" unless outs.include?(parts[3].downcase)
            end
          when 'steps'
            sid = parts[1]
            findings << "job `#{jid}`: `steps.#{sid}` names no step id of this job" if sid && sid != '*' && step_ids.none? { |x| x.downcase == sid.downcase }
          when 'matrix'
            findings << "job `#{jid}`: uses `matrix.` but has no strategy.matrix" unless has_matrix
          when 'inputs'
            nm = parts[1]
            findings << "job `#{jid}`: `inputs.#{nm}` is declared by no trigger" if nm && inputs.none? { |x| x.downcase == nm.downcase }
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
