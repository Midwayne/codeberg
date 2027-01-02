import type { RefObject } from 'react';

import type { EvidencePreview, ReviewExample, ReviewSummary } from './training';
import type { ReviewDecision } from './training-review-model';
import type { useReviewScreen } from './use-review-screen';

export type Decision = ReviewDecision;

export type ReviewScreenState = ReturnType<typeof useReviewScreen>;

export type SelectedReviewDetailProps = {
  state: ReviewScreenState & { selected: ReviewSummary; example: ReviewExample };
};

export type ReviewDetailProps = {
  trainingEnabled?: boolean;
  evalEnabled?: boolean;
  row: ReviewSummary;
  example: ReviewExample;
  destination: 'training' | 'eval';
  onDestination: (value: 'training' | 'eval') => void;
  verified: string[];
  onVerified: (path: string) => void;
  otherPaths: string;
  onOtherPaths: (value: string) => void;
  expected: string;
  onExpected: (value: string) => void;
  saving: boolean;
  error?: string;
  canNext?: boolean;
  onDecide: (decision: Decision) => void;
  onNext: () => void;
};

export type ReviewDetailViewState = {
  row: ReviewSummary;
  answer: string;
  example: ReviewExample;
  feedback: ReviewExample['feedback'][number] | undefined;
  allEvidence: Map<string, EvidencePreview>;
  saving: boolean;
  error?: string;
  errorId: string;
  trainingEnabled: boolean;
  onDestination: (value: 'training' | 'eval') => void;
  destination: 'training' | 'eval';
  evalEnabled: boolean;
  choices: EvidencePreview[];
  verified: string[];
  onVerified: (path: string) => void;
  otherPaths: string;
  onOtherPaths: (value: string) => void;
  expected: string;
  onExpected: (value: string) => void;
  errorRef: RefObject<HTMLParagraphElement | null>;
  onDecide: (decision: Decision) => void;
  canNext: boolean;
  onNext: () => void;
};
