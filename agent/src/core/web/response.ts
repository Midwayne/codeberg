type TextResponse = {
  body?: ReadableStream<Uint8Array> | null;
  text(): Promise<string>;
};

/** Read at most the byte budget and cancel the stream on overflow or decoding failure. */
export async function readCapped(
  response: TextResponse,
  maxBytes: number,
  options?: TextDecoderOptions,
): Promise<{ body: string; truncated: boolean }> {
  const stream = response.body;
  if (!stream || typeof stream.getReader !== 'function') {
    const text = await response.text();
    const bytes = new TextEncoder().encode(text);

    if (bytes.length <= maxBytes) return { body: text, truncated: false };

    const body = new TextDecoder('utf-8', options).decode(bytes.subarray(0, maxBytes));

    return { body, truncated: true };
  }

  const reader = stream.getReader();
  const decoder = new TextDecoder('utf-8', options);
  let body = '';
  let remaining = maxBytes;
  let complete = false;

  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) {
        complete = true;

        return { body: body + decoder.decode(), truncated: false };
      }

      if (value.byteLength > remaining) {
        body += decoder.decode(value.subarray(0, remaining));

        return { body, truncated: true };
      }

      remaining -= value.byteLength;
      body += decoder.decode(value, { stream: true });
    }
  } finally {
    if (!complete) await reader.cancel().catch(() => {});

    reader.releaseLock();
  }
}
