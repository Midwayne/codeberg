export const SUBAGENT_TYPES = ['explorer', 'worker'] as const;

export type SubagentType = (typeof SUBAGENT_TYPES)[number];
