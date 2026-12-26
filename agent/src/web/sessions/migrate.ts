import { copySessions } from './copy.js';

const [format, source, destination] = process.argv.slice(2);
if (!['sqlite', 'json'].includes(format) || !source || !destination || !process.env.CODEBERG_AGENT_WORKER) {
  throw new Error('Set CODEBERG_AGENT_WORKER and run node dist/migrate.js sqlite|json SOURCE NEW_DIRECTORY');
}

const count = await copySessions(source, destination, format === 'sqlite');
console.log('Verified chats:', count);
