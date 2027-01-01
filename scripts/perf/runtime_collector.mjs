// Simulate a PID change and reject only the replacement registration.
const endpoint = process.env.CODEBERG_DAEMON_URL + '/resources';
const fetch = globalThis.fetch;
let registrations = 0;

globalThis.fetch = async (input, init) => {
  if (String(input) === endpoint + '/clients') {
    registrations++;
    if (registrations === 2) return new Response(null, { status: 503 });
  }

  const response = await fetch(input, init);
  if (String(input) !== endpoint || registrations !== 1) return response;

  const headers = new Headers(response.headers);
  headers.set('X-Codeberg-Pid', '0');

  return new Response(response.body, { status: response.status, headers });
};
