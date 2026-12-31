import { expect, it, vi } from 'vitest';

import { readCapped } from './response.js';

it('uses a byte budget for text-only responses', async () => {
  const response = { text: async () => 'ééa' };

  await expect(readCapped(response, 4)).resolves.toEqual({ body: 'éé', truncated: true });
});

it('preserves split UTF-8 and cancels the reader as soon as a chunk crosses the limit', async () => {
  const cancel = vi.fn();
  const body = new ReadableStream<Uint8Array>({
    start(controller) {
      controller.enqueue(Uint8Array.of(0xc3));
      controller.enqueue(Uint8Array.of(0xa9, 0x61, 0x62));
    },
    cancel,
  });

  const response = new Response(body);

  await expect(readCapped(response, 3)).resolves.toEqual({ body: 'éa', truncated: true });
  expect(cancel).toHaveBeenCalledOnce();
  expect(body.locked).toBe(false);
});
