import type { Dispatch, KeyboardEvent, PointerEvent, SetStateAction } from 'react';

import type { CleanupCategory, CleanupPreview, ResourceSample } from './resources';
import type { sections } from './settings-styles';

export type SettingsSectionId = (typeof sections)[number]['id'];

export type CleanupPreviewErrorProps = {
  state: {
    previewError: string;
    setRevision: Dispatch<SetStateAction<number>>;
  };
};

export type CleanupConfirmationProps = {
  confirming: boolean;
  count: number;
  selected: CleanupCategory[];
  busy: boolean;
  remove: () => void;
  setConfirming: Dispatch<SetStateAction<boolean>>;
};

export type CleanupSelectionProps = {
  preview: CleanupPreview | undefined;
  previewError: string;
  days: number;
  setDays: Dispatch<SetStateAction<number>>;
  setConfirming: Dispatch<SetStateAction<boolean>>;
  setResult: Dispatch<SetStateAction<string>>;
  setError: Dispatch<SetStateAction<string>>;
  selected: CleanupCategory[];
  setSelected: Dispatch<SetStateAction<CleanupCategory[]>>;
  busy: boolean;
};

export type ResourcePlotProps = {
  title: string;
  active: ResourceSample | undefined;
  tooltipId: string;
  point: (event: PointerEvent<SVGSVGElement>) => void;
  setActiveTimestamp: Dispatch<SetStateAction<number | undefined>>;
  latest: ResourceSample;
  navigate: (event: KeyboardEvent<SVGSVGElement>) => void;
  points: string;
  rows: ResourceSample[];
  x: (row: ResourceSample) => number;
  y: (row: ResourceSample) => number;
};
