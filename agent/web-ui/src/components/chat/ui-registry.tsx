import { defineCatalog } from '@json-render/core';
import { defineRegistry, type ComponentRegistry, type ComponentRenderProps } from '@json-render/react';
import { schema } from '@json-render/react/schema';
import { shadcnComponents, shadcnComponentDefinitions as definitions } from '@json-render/shadcn';
import { useId, useState } from 'react';

import { renderLinkConfirmation } from './link-confirmation';
import { results, SearchResults } from './search-results';
import { bars, BarChart, flow, Flow } from './visualizations';

const catalog = defineCatalog(schema, { components: definitions, actions: {} });
const standard = defineRegistry(catalog, { components: shadcnComponents });
const views: ComponentRegistry = { ...standard.registry, SearchResults, BarChart, Flow };
const components = { ...definitions, SearchResults: { props: results }, BarChart: { props: bars }, Flow: { props: flow } };

function SafeLink({ element, on }: ComponentRenderProps<{ label: string; href: string }>) {
  const [url, setUrl] = useState<string>();
  const { href, label } = element.props;

  function activate() {
    const press = on('press');
    press.emit();

    if (!press.shouldPreventDefault && /^https?:\/\//i.test(href)) setUrl(href);
  }

  return (
    <>
      <button type="button" className="text-sm underline" onClick={activate}>{label}</button>
      {url && renderLinkConfirmation({
        url,
        isOpen: true,
        onClose: () => setUrl(undefined),
        onConfirm: () => window.open(url, '_blank', 'noopener,noreferrer'),
      })}
    </>
  );
}

views.Link = SafeLink;

// Validate after expression resolution so bindings cannot bypass component constraints.
function checked(type: keyof typeof components) {
  const View = views[type]!;
  const validator = components[type].props;
  const defaults = Object.fromEntries(Object.keys(validator.shape).map(key => [key, null]));

  return function CheckedView(input: ComponentRenderProps) {
    const id = useId();
    const props = { ...input.element.props };

    delete props.className;
    if (type !== 'Avatar' && 'name' in props) props.name = id;
    if ('src' in props && !/^data:image\/(png|jpeg|gif|webp);base64,/i.test(String(props.src))) props.src = null;

    const parsed = validator.safeParse({ ...defaults, ...props });

    if (!parsed.success || !safeProps(type, parsed.data)) {
      return <code>Invalid {type} properties</code>;
    }

    return <View {...input} element={{ ...input.element, props: parsed.data }} />;
  };
}

function safeProps(type: string, props: Record<string, unknown>) {
  if (type === 'Pagination' && [props.page, props.totalPages].some(v => Number(v) > 100000)) return false;
  if (type === 'Input' && props.type === 'password') return false;
  if (Array.isArray(props.checks) && props.checks.some(check => check.type === 'pattern')) return false;

  return true;
}

export const registry: ComponentRegistry = Object.fromEntries(
  (Object.keys(components) as (keyof typeof components)[]).map(type => [type, checked(type)]),
);
