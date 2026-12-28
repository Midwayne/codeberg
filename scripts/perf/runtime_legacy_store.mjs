// Run the bundled release reader only on the supplied disposable copy.
import { pathToFileURL } from 'node:url';

const [reader, directory] = process.argv.slice(2);
if (!reader || !directory) throw new Error('Pass a reader and a copied chat store');

const { WebSessionStore } = await import(pathToFileURL(reader));
const store = new WebSessionStore(directory);
const chat = await store.load('seed');
const branch = await store.load('branch');
const rows = await store.list();

process.stdout.write(JSON.stringify({ chat, branch, rows }));
