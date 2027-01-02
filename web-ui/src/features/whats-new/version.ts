// eslint-disable-next-line no-restricted-imports -- repo-root raw asset outside src/
import rawVersion from '../../../../VERSION?raw';

/** The release this UI was built from; VERSION is the single source of truth. */
export const APP_VERSION = rawVersion.trim();
