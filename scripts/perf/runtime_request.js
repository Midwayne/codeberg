window.measureRequest = async ({ path, method, project, body }) => {
  const headers = { 'X-Codeberg-Project': project, 'Content-Type': 'application/json' };
  const payload = body === null ? undefined : JSON.stringify(body);

  const start = performance.now();
  const response = await fetch(path, { method, headers, body: payload });
  const buffer = await response.arrayBuffer();
  const elapsed = performance.now() - start;

  if (!response.ok) throw new Error(`Unexpected status ${response.status}`);

  return {
    elapsed: Number(elapsed.toFixed(3)),
    bytes: { sent: new TextEncoder().encode(payload ?? '').length, received: buffer.byteLength },
    data: buffer.byteLength ? JSON.parse(new TextDecoder().decode(buffer)) : null,
  };
};
