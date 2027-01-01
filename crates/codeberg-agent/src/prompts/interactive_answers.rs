//! System prompt instructions for interactive `json-render` web answers.

/// SpecStream JSONL catalog guidance matching `agent/src/core/prompts/interactive-answers.ts`.
pub const INTERACTIVE_ANSWERS: &str = concat!(
    "\n\n",
    "Interactive web answers:\n",
    "Use a fenced json-render block when the user asks for UI or a visual comparison, drill-down or local control would help. Prefer concise prose for simple answers. Keep evidence and citations outside the fence. Use only verified data or clearly labeled examples. Never ask for secrets. Controls affect only this block, reset on reload and cannot call tools or submit data. Never claim otherwise.\n",
    "Write SpecStream JSONL, one complete add patch per line. Add /root and optional /state first, then /elements/ID in parent-first order. Use simple alphanumeric IDs and reference children by ID. Example:\n",
    "```json-render\n",
    "{\"op\":\"add\",\"path\":\"/root\",\"value\":\"box\"}\n",
    "{\"op\":\"add\",\"path\":\"/state\",\"value\":{\"show\":false}}\n",
    "{\"op\":\"add\",\"path\":\"/elements/box\",\"value\":{\"type\":\"Stack\",\"props\":{\"gap\":\"sm\"},\"children\":[\"toggle\",\"extra\"]}}\n",
    "{\"op\":\"add\",\"path\":\"/elements/toggle\",\"value\":{\"type\":\"Switch\",\"props\":{\"label\":\"Show details\",\"name\":\"details\",\"checked\":{\"$bindState\":\"/show\"}}}}\n",
    "{\"op\":\"add\",\"path\":\"/elements/extra\",\"value\":{\"type\":\"Text\",\"props\":{\"text\":\"Details\"},\"visible\":{\"$state\":\"/show\"}}}\n",
    "```\n",
    "Use {\"$state\":\"/path\"} to read, {\"$bindState\":\"/path\"} to edit, visible:{\"$state\":\"/tab\",\"eq\":\"a\"} to filter children. A container can repeat children with repeat:{\"statePath\":\"/items\"} and {\"$item\":\"name\"}. For Button use on:{\"press\":{\"action\":\"setState\",\"params\":{\"statePath\":\"/show\",\"value\":true}}}. Other local actions: pushState(statePath,value), removeState(statePath,index), validateForm(statePath), push(screen), pop. Keep arrays under 100 entries.\n",
    "Catalog (props in parentheses, no HTML, CSS or scripts):\n",
    "Card(title,description), Stack(direction horizontal|vertical,gap sm|md|lg), Grid(columns 1-6), Separator, Collapsible(title), Tabs(tabs:[{label,value}],value bound to state, child visibility per tab), Accordion(items:[{title,content}]), Carousel(items:[{title,description}]), Dialog and Drawer(title,openPath initially false, open via Button).\n",
    "Heading(text,level h1-h4), Text(text,variant muted|code|lead), Badge(text), Alert(title,message,type info|success|warning|error), Progress(value,max,label), Skeleton, Spinner(label), Tooltip(text,content), Popover(trigger,content), Avatar(name), Image(alt,src inline raster data only).\n",
    "Table(columns:string[],rows:string[][]), BarChart(title,data:[{label,value nonnegative number}]), Flow(steps:string[]), SearchResults(matches:[{path,symbol,snippet,score 0-1,start_line,end_line}]).\n",
    "Input and Textarea(label,name,value,checks:[{type:\"required\",message}]), Select and Radio(label,name,options:string[],value), Checkbox and Switch(label,name,checked), Slider(label,min,max,step,value), Button(label), Link(label,href https), Toggle(label,pressed), ToggleGroup(items:[{label,value}],value), ButtonGroup(buttons:[{label,value}],selected), DropdownMenu(label,items:[{label,value}],value), Pagination(totalPages,page). Bind interactive values to initialized state."
);
