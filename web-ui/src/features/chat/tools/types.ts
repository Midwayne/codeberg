import type { ReactNode } from 'react';

import type { ToolView } from '@/features/chat/messages/types';

import type { HybridHit } from './evidence-extract';

export type DisplayHit = HybridHit;

export type SpilledOutputProps = { name: string; output: string };

export type ToolPendingProps = { name: string; part: ToolView };

export type ToolErrorProps = { name: string; message: string };

export type SearchResultsProps = { part: ToolView };

export type HybridSearchResultsProps = { part: ToolView };

export type ChunkHitsProps = { title: string; part: ToolView };

export type ChunkDetailProps = { part: ToolView };

export type GrepResultsProps = { title: string; part: ToolView };

export type FindReferencesResultsProps = { part: ToolView };

export type TracePathResultsProps = { part: ToolView };

export type FileContentProps = { part: ToolView };

export type FileListProps = { title: string; part: ToolView };

export type ReposListProps = { part: ToolView };

export type TextOutputProps = { title: string; part: ToolView };

export type GenericToolProps = { part: ToolView; name: string };

export type HitListProps = { icon: ReactNode; title: string; hits: DisplayHit[] };

export type SourceCardProps = { hit: DisplayHit };

export type JsonBlockProps = { label: string; value: unknown };
