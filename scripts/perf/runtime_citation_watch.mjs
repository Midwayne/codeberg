// Only loaded in temporary populated citation fixtures.
import fs from 'node:fs';
import { syncBuiltinESMExports } from 'node:module';
import { join } from 'node:path';

import './runtime_citation_bench.mjs';
import { home } from './runtime_pending.mjs';

const watch = fs.watch;
const directory = join(home, 'sample', 'cited');
const marker = join(home, 'citation-watch');

fs.watch = function (path, ...args) {
  const watcher = watch.call(this, path, ...args);

  if (path === directory) {
    fs.appendFileSync(marker, 'open\n');
    watcher.once('close', () => fs.appendFileSync(marker, 'close\n'));
  }

  return watcher;
};

syncBuiltinESMExports();
