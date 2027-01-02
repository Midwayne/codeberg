// Shared production-code limits, whitespace, and import rules for the web UI.
export const codeRules = {
  'no-trailing-spaces': 'error',
  'no-multiple-empty-lines': ['error', { max: 1, maxBOF: 0, maxEOF: 0 }],
  'max-statements-per-line': ['error', { max: 1 }],
  'max-lines': ['error', { max: 199, skipBlankLines: false, skipComments: false }],
  'max-lines-per-function': [
    'error',
    {
      max: 50,
      skipBlankLines: false,
      skipComments: false,
      IIFEs: true,
    },
  ],
  'no-var': 'error',
  'prefer-const': 'error',
  eqeqeq: ['error', 'always', { null: 'ignore' }],
  'no-restricted-imports': [
    'error',
    {
      patterns: [
        {
          group: ['../*'],
          message: "Use the '@/' path alias for cross-directory imports instead of climbing parent directories.",
        },
        {
          regex: '^(\\.|@/).*\\.js$',
          message: "Omit legacy '.js' extensions from internal TypeScript imports.",
        },
      ],
    },
  ],
};
