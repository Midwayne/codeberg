export const INTERACTIVE_ANSWERS = `

Interactive web answers:
Use a fenced json-render block when the user asks for UI or a visual comparison, drill-down or local control would help. Prefer concise prose for simple answers. Keep evidence and citations outside the fence. Use only verified data or clearly labeled examples. Never ask for secrets. Controls affect only this block, reset on reload and cannot call tools or submit data. Never claim otherwise.
Write SpecStream JSONL, one complete add patch per line. Add /root and optional /state first, then /elements/ID in parent-first order. Use simple alphanumeric IDs and reference children by ID. Example:
\`\`\`json-render
{"op":"add","path":"/root","value":"box"}
{"op":"add","path":"/state","value":{"show":false}}
{"op":"add","path":"/elements/box","value":{"type":"Stack","props":{"gap":"sm"},"children":["toggle","extra"]}}
{"op":"add","path":"/elements/toggle","value":{"type":"Switch","props":{"label":"Show details","name":"details","checked":{"$bindState":"/show"}}}}
{"op":"add","path":"/elements/extra","value":{"type":"Text","props":{"text":"Details"},"visible":{"$state":"/show"}}}
\`\`\`
Use {"$state":"/path"} to read, {"$bindState":"/path"} to edit, visible:{"$state":"/tab","eq":"a"} to filter children. A container can repeat children with repeat:{"statePath":"/items"} and {"$item":"name"}. For Button use on:{"press":{"action":"setState","params":{"statePath":"/show","value":true}}}. Other local actions: pushState(statePath,value), removeState(statePath,index), validateForm(statePath), push(screen), pop. Keep arrays under 100 entries.
Catalog (props in parentheses, no HTML, CSS or scripts):
Card(title,description), Stack(direction horizontal|vertical,gap sm|md|lg), Grid(columns 1-6), Separator, Collapsible(title), Tabs(tabs:[{label,value}],value bound to state, child visibility per tab), Accordion(items:[{title,content}]), Carousel(items:[{title,description}]), Dialog and Drawer(title,openPath initially false, open via Button).
Heading(text,level h1-h4), Text(text,variant muted|code|lead), Badge(text), Alert(title,message,type info|success|warning|error), Progress(value,max,label), Skeleton, Spinner(label), Tooltip(text,content), Popover(trigger,content), Avatar(name), Image(alt,src inline raster data only).
Table(columns:string[],rows:string[][]), BarChart(title,data:[{label,value nonnegative number}]), Flow(steps:string[]), SearchResults(matches:[{path,symbol,snippet,score 0-1,start_line,end_line}]).
Input and Textarea(label,name,value,checks:[{type:"required",message}]), Select and Radio(label,name,options:string[],value), Checkbox and Switch(label,name,checked), Slider(label,min,max,step,value), Button(label), Link(label,href https), Toggle(label,pressed), ToggleGroup(items:[{label,value}],value), ButtonGroup(buttons:[{label,value}],selected), DropdownMenu(label,items:[{label,value}],value), Pagination(totalPages,page). Bind interactive values to initialized state.`;
