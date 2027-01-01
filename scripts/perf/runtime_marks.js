// All browser milestones share the navigation clock. Observe the SSE stream
// independently so the app still consumes its original response.
const marks = window.runtimeMarks = { turns: [] };

document.addEventListener('keydown', event => {
  if (event.key === 'Enter' && event.target.matches('textarea')) {
    marks.turns.push({ submit: performance.now() });
  }
}, true);

async function firstText(body, turn) {
  const reader = body.pipeThrough(new TextDecoderStream()).getReader();
  let tail = '';

  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;

      const lines = (tail + value).split('\n');
      tail = lines.pop();

      for (const line of lines) {
        if (!line.startsWith('data: {')) continue;

        const part = JSON.parse(line.slice(6));
        if (part.type === 'text-delta' && part.delta) {
          turn.token = performance.now();
          return;
        }
      }
    }
  } finally {
    void reader.cancel();
  }
}

const originalFetch = window.fetch.bind(window);
window.fetch = async (...args) => {
  const response = await originalFetch(...args);
  if (response.url && new URL(response.url).pathname === '/api/chat') {
    const turn = marks.turns.at(-1);
    turn.headers = performance.now();
    void firstText(response.clone().body, turn);
  }
  return response;
};

// Sample on animation frames to avoid counting Playwright locator backoff.
function observeRow() {
  const row = document.querySelector('#chat-sidebar li button[title]');
  if (row && row.getClientRects().length && row.getBoundingClientRect().top < innerHeight) {
    marks.row = performance.now();
    return;
  }

  requestAnimationFrame(observeRow);
}
requestAnimationFrame(observeRow);

marks.startup = () => {
  const requests = performance.getEntriesByType('resource');
  const list = requests.find(r => new URL(r.name).pathname === '/api/sessions');
  const handlers = requests.filter(r =>
    /^[/]api[/](sessions|commands|settings[/]canvas|schedules|meta|learning|models)([/]|$)/.test(new URL(r.name).pathname)
  );

  return {
    html: performance.getEntriesByType('navigation')[0].responseEnd,
    paint: performance.getEntriesByName('first-paint')[0].startTime,
    first_handler_request: Math.min(...handlers.map(r => r.startTime)),
    list_request: list.startTime,
    list_response: list.responseEnd,
    row: marks.row,
    open: performance.now(),
  };
};
