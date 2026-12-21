// A fake Anthropic Messages API for scripts/test-agent-build-isolation.sh. It never talks to the
// network: it listens on 127.0.0.1, writes every request it gets (method, path, body) to a file of
// its own in <log dir>, and answers each /v1/messages call with the next line of <plan file>:
//   text:<words>                 a text reply that ends the turn
//   tool:<tool name>:<json>      one tool call with that input
// Past the end of the plan it answers "text:done". Anything else (count_tokens, a HEAD probe) gets a
// small JSON body. It writes its port to <port file> once it listens.
//
//   node scripts/test-agent-build-isolation-api.js <log dir> <port file> <plan file>
'use strict';
const http = require('http');
const fs = require('fs');
const path = require('path');

const [logDir, portFile, planFile] = process.argv.slice(2);
const plan = fs.readFileSync(planFile, 'utf8').split('\n').filter((l) => l.length > 0);
let count = 0;
let step = 0;

function sse(res, event, data) {
  res.write(`event: ${event}\ndata: ${JSON.stringify(data)}\n\n`);
}

function reply(line) {
  if (line.startsWith('tool:')) {
    const rest = line.slice('tool:'.length);
    const cut = rest.indexOf(':');
    return {
      block: { type: 'tool_use', id: `toolu_${count}`, name: rest.slice(0, cut), input: JSON.parse(rest.slice(cut + 1)) },
      stop: 'tool_use',
    };
  }
  return { block: { type: 'text', text: line.slice('text:'.length) }, stop: 'end_turn' };
}

const server = http.createServer((req, res) => {
  let body = '';
  req.on('data', (chunk) => { body += chunk; });
  req.on('end', () => {
    count += 1;
    fs.writeFileSync(path.join(logDir, `request-${String(count).padStart(3, '0')}.txt`), `${req.method} ${req.url}\n${body}`);
    if (req.method !== 'POST' || !req.url.startsWith('/v1/messages') || req.url.includes('count_tokens')) {
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ input_tokens: 10 }));
      return;
    }
    let request = {};
    try { request = JSON.parse(body); } catch (e) { request = {}; }
    const { block, stop } = reply(plan[step] || 'text:done');
    step += 1;
    const usage = { input_tokens: 10, output_tokens: 5, cache_read_input_tokens: 0, cache_creation_input_tokens: 0 };
    const message = { id: `msg_${count}`, type: 'message', role: 'assistant', model: request.model || 'model', content: [], stop_reason: null, stop_sequence: null, usage };
    if (!request.stream) {
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ ...message, content: [block], stop_reason: stop }));
      return;
    }
    res.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-cache' });
    sse(res, 'message_start', { type: 'message_start', message });
    if (block.type === 'text') {
      sse(res, 'content_block_start', { type: 'content_block_start', index: 0, content_block: { type: 'text', text: '' } });
      sse(res, 'content_block_delta', { type: 'content_block_delta', index: 0, delta: { type: 'text_delta', text: block.text } });
    } else {
      sse(res, 'content_block_start', { type: 'content_block_start', index: 0, content_block: { type: 'tool_use', id: block.id, name: block.name, input: {} } });
      sse(res, 'content_block_delta', { type: 'content_block_delta', index: 0, delta: { type: 'input_json_delta', partial_json: JSON.stringify(block.input) } });
    }
    sse(res, 'content_block_stop', { type: 'content_block_stop', index: 0 });
    sse(res, 'message_delta', { type: 'message_delta', delta: { stop_reason: stop, stop_sequence: null }, usage: { output_tokens: 5 } });
    sse(res, 'message_stop', { type: 'message_stop' });
    res.end();
  });
});
server.listen(0, '127.0.0.1', () => fs.writeFileSync(portFile, String(server.address().port)));
