local t = astral.i18n.t

local WIDTH = 432
local SCALE = 3
local PADDING = 8
local GAP = 4
local COLUMNS = 3
local HEADER_HEIGHT = 30
local TITLE_SIZE = 15
local META_SIZE = 10
local META_BASELINE = 0.9
local LINE_BOX = 1.2
local TILE_HEIGHT = 22
local TILE_PADDING = 8
local TILE_RADIUS = 7
local CARD_RADIUS = 12
local LABEL_SIZE = 10
local VALUE_SIZE = 11
local LABEL_GAP = 8
local WRAP_LINE = 14
local MAX_TILE_LINES = 4
local FOOTER_HEIGHT = 30
local ALT_BADGE_ROOM = 64
local MAX_ALT_TEXT = 1024
local SHORT_PHOENIX = 8
local SEPARATOR = " · "
local READY = "ready"
local CARD_NAME = "astral-debug.png"

local CARD = 0xFF0F1115
local TILE = 0xFF171A21
local LABEL = 0xFF6B7280
local VALUE = 0xFFF3F4F6
local DIM = 0xFF9CA3AF
local COMMIT = 0xFFA78BFA
local GOOD = 0xFF34D399
local WARN = 0xFFFBBF24
local BAD = 0xFFF87171
local FOOTER = 0xFF15181E

local ALT_DROP_ORDER = {
	"plugins_failed",
	"markers",
	"https",
	"binary",
	"signer",
	"install",
	"source",
	"framework",
	"jailbreak",
}
local CHANNELS = { canary = "alpha", alpha = "alpha", ptb = "stable", stable = "stable", beta = "beta" }
local ALT_FIELDS = {
	{ "astral", "astral" },
	{ "commit", "commit" },
	{ "loader", "image" },
	{ "framework", "framework" },
	{ "jailbreak", "jailbreak" },
}

local function present(environment, key)
	local value = environment[key]
	if type(value) == "string" and value != "" then
		return value
	end
	return nil
end

local function span(text, color)
	return { text = text, color = color }
end

local function split(text, separator)
	local parts = {}
	local start = 1
	while true do
		local found = text:find(separator, start, true)
		if not found then
			parts[#parts + 1] = text:sub(start)
			return parts
		end
		parts[#parts + 1] = text:sub(start, found - 1)
		start = found + #separator
	end
end

local function binary_text(binary)
	local kept = {}
	for split(binary, SEPARATOR) as part do
		local noise = part:match("^%d+ dylibs$") or part:match("^%d+ injected$") or part:match("^UUID %S+$")
		if not noise then
			kept[#kept + 1] = part
		end
	end
	return table.concat(kept, SEPARATOR)
end

local function kept_markers(environment)
	local kept = {}
	for type(environment.markers) == "table" and environment.markers or {} as marker do
		if type(marker) == "string" and not marker:match("^%d+ Hz$") then
			kept[#kept + 1] = marker
		end
	end
	return table.concat(kept, SEPARATOR)
end

local function framework_version(framework)
	return (framework:gsub("(%d[%w%._]*)%-%d+$", "%1"))
end

local function discord_parts(environment)
	local full = present(environment, "discord") or "?"
	local version, build = full:match("^(%S+) %((%S+)%)$")
	local named
	if not version then
		version, named, build = full:match("^(%S+) %- (%a+) · (%d+)$")
	end
	local raw = (present(environment, "discord_channel") or named or ""):lower()
	local channel = CHANNELS[raw] or (raw != "" and raw or nil)
	return { version = version or full, build = build, channel = channel }
end

local function plugin_counts(environment)
	local counts = { enabled = 0, installed = 0, failed = {} }
	for type(environment.plugin_list) == "table" and environment.plugin_list or {} as plugin do
		counts.installed += 1
		if plugin.enabled == true then
			counts.enabled += 1
		end
		if plugin.failed == true then
			counts.failed[#counts.failed + 1] = plugin.name or plugin.id or ""
		end
	end
	return counts
end

local function https_spans(https)
	if type(https) != "table" then
		return {}
	end
	local issuer = type(https.issuer) == "string" and https.issuer != "" and https.issuer or nil
	if https.intercepted == true then
		return { span("MITM · " .. (issuer or "unknown CA"), WARN) }
	end
	if type(https.failure) == "string" and https.failure != "" then
		return { span("unchecked · " .. https.failure, DIM) }
	end
	return { span("direct", VALUE), span(issuer and " · " .. issuer or "", DIM) }
end

local function system_spans(environment)
	local system = present(environment, "system") or "?"
	local build = present(environment, "os_build")
	if build and not system:find("(", 1, true) then
		system = $"{system} ({build})"
	end
	local spans = { span(system, VALUE) }
	if present(environment, "os_beta") then
		spans[#spans + 1] = span(" · beta", WARN)
	end
	return spans
end

local function crash_spans(environment)
	local recent = tonumber(environment.crashes_24h) or 0
	local last = present(environment, "last_report")
	if recent > 0 then
		local spans = { span($"{recent} in 24h", BAD) }
		if last then
			spans[#spans + 1] = span(" · " .. last, DIM)
		end
		return spans
	end
	return last and { span(last, WARN) } or {}
end

local function single(value)
	return value and { span(value, VALUE) } or {}
end

local function rows(environment)
	local discord = discord_parts(environment)
	local counts = plugin_counts(environment)
	local list = {}
	local function add(label, spans)
		if #spans > 0 then
			list[#list + 1] = { label = label, spans = spans }
		end
	end
	local injection = { span(present(environment, "image") or "astral", VALUE) }
	local framework = present(environment, "framework")
	if framework then
		injection[#injection + 1] = span(" · " .. framework_version(framework), DIM)
	end
	add("injection", injection)
	local details = {}
	details[#details + 1] = discord.channel
	details[#details + 1] = discord.build
	local discord_row = { span(discord.version, VALUE), span(" " .. table.concat(details, SEPARATOR), DIM) }
	local compatibility = present(environment, "compatibility")
	if compatibility == READY then
		discord_row[#discord_row + 1] = span(SEPARATOR, DIM)
		discord_row[#discord_row + 1] = span("supported", GOOD)
	elseif compatibility then
		discord_row[#discord_row + 1] = span(SEPARATOR, DIM)
		discord_row[#discord_row + 1] = span(compatibility, WARN)
	end
	add("discord", discord_row)
	add("source", single(present(environment, "source")))
	add("device", { span(present(environment, "device_name") or present(environment, "device") or "?", VALUE) })
	add("system", system_spans(environment))
	add("plugins", { span($"{counts.enabled}/{counts.installed}", VALUE) })
	local install = present(environment, "install")
	add("install", single(install and (install:gsub("`", ""))))
	add("signer", single(present(environment, "signer")))
	local binary = present(environment, "binary")
	add("binary", single(binary and binary_text(binary)))
	local markers = kept_markers(environment)
	add("markers", single(markers != "" and markers or nil))
	add("https", https_spans(environment.https))
	local phoenix = present(environment, "phoenix")
	if phoenix then
		local spans = { span(phoenix:sub(1, SHORT_PHOENIX), VALUE) }
		local engine = present(environment, "engine")
		if engine and engine != "Phoenix" then
			spans[#spans + 1] = span(" · " .. engine, DIM)
		end
		add("phoenix", spans)
	end
	add("failing", #counts.failed > 0 and { span(table.concat(counts.failed, SEPARATOR), BAD) } or {})
	add("crashes", crash_spans(environment))
	return list
end

local function measure(text, size, weight)
	return astral.image.measure(text, size, weight or astral.FontWeight.Regular)
end

local function spans_width(spans)
	local width = 0
	for spans as item do
		width += measure(item.text, VALUE_SIZE)
	end
	return width
end

local function characters(text)
	local list = {}
	for _, code in utf8.codes(text) do
		list[#list + 1] = utf8.char(code)
	end
	return list
end

local function words(text)
	local list = {}
	local current = ""
	for characters(text) as character do
		current ..= character
		if character == " " then
			list[#list + 1] = current
			current = ""
		end
	end
	if current != "" then
		list[#list + 1] = current
	end
	return list
end

local function split_long(piece, room)
	local parts = { "" }
	for characters(piece) as character do
		local current = parts[#parts] .. character
		if measure(current, VALUE_SIZE) > room and utf8.len(current) > 1 then
			parts[#parts + 1] = character
		else
			parts[#parts] = current
		end
	end
	return parts
end

local function push_piece(line, piece, color)
	local last = line[#line]
	if last and last.color == color then
		last.text ..= piece
	else
		line[#line + 1] = span(piece, color)
	end
end

local function wrap(spans, room)
	local lines = { {} }
	local used = 0
	for spans as item do
		for words(item.text) as word do
			for split_long(word, room) as piece do
				local width = measure(piece, VALUE_SIZE)
				if used + width > room and #lines[#lines] > 0 then
					lines[#lines + 1] = {}
					used = 0
				end
				if used == 0 then
					piece = piece:gsub("^%s+", "")
				end
				push_piece(lines[#lines], piece, item.color)
				used += measure(piece, VALUE_SIZE)
			end
		end
	end
	local kept = {}
	for lines as line do
		if #line > 0 then
			kept[#kept + 1] = line
		end
	end
	return kept
end

local function column_width()
	return (WIDTH - PADDING * 2 - GAP * (COLUMNS - 1)) / COLUMNS
end

local function columns_width(columns)
	return column_width() * columns + GAP * math.max(columns - 1, 0)
end

local function tile(label, spans)
	local label_width = measure(label, LABEL_SIZE)
	local needed = TILE_PADDING * 2 + label_width + LABEL_GAP + spans_width(spans)
	for columns = 1, COLUMNS do
		if columns_width(columns) >= needed then
			return { label = label, label_width = label_width, lines = { spans }, columns = columns }
		end
	end
	local room = columns_width(COLUMNS) - TILE_PADDING * 2 - label_width - LABEL_GAP
	local lines = wrap(spans, room)
	while #lines > MAX_TILE_LINES do
		lines[#lines] = nil
	end
	return { label = label, label_width = label_width, lines = lines, columns = COLUMNS }
end

local function tile_height(item)
	return TILE_HEIGHT + math.max(#item.lines - 1, 0) * WRAP_LINE
end

local function taken(row)
	local sum = 0
	for row as item do
		sum += item.columns
	end
	return sum
end

local function packed(tiles)
	local packed_rows = {}
	for tiles as item do
		local placed = false
		for packed_rows as row do
			if taken(row) + item.columns <= COLUMNS then
				row[#row + 1] = item
				placed = true
				break
			end
		end
		if not placed then
			packed_rows[#packed_rows + 1] = { item }
		end
	end
	for packed_rows as row do
		row[#row].columns += COLUMNS - taken(row)
	end
	return packed_rows
end

local function text_item(x, y, text, size, color)
	return { type = astral.ImageItemType.Text, x = x, y = y, text = text, size = size, color = color }
end

local function rect(x, y, width, height, radius, color)
	return { type = astral.ImageItemType.Rect, x = x, y = y, w = width, h = height, radius = radius, color = color }
end

local function line_top(top, size)
	return top + (TILE_HEIGHT - size * LINE_BOX) / 2
end

local function draw_tile(items, item, x, top, height)
	items[#items + 1] = rect(x, top, columns_width(item.columns), height, TILE_RADIUS, TILE)
	items[#items + 1] = text_item(x + TILE_PADDING, line_top(top, LABEL_SIZE), item.label, LABEL_SIZE, LABEL)
	local start = x + TILE_PADDING + item.label_width + LABEL_GAP
	for index, line in ipairs(item.lines) do
		local cursor = start
		for line as piece do
			items[#items + 1] =
				text_item(cursor, line_top(top, VALUE_SIZE) + (index - 1) * WRAP_LINE, piece.text, VALUE_SIZE, piece.color)
			cursor += measure(piece.text, VALUE_SIZE)
		end
	end
end

local function status(environment)
	local failed = #plugin_counts(environment).failed
	if failed > 0 then
		return $"● {failed} failing", BAD
	end
	if (tonumber(environment.crashes_24h) or 0) > 0 then
		return "● crashing", BAD
	end
	return "● healthy", GOOD
end

local function draw_header(items, environment, stamp)
	local title_top = (HEADER_HEIGHT - TITLE_SIZE * LINE_BOX) / 2 + PADDING / 2
	local title = text_item(PADDING + TILE_PADDING / 2, title_top, "astral", TITLE_SIZE, VALUE)
	title.weight = astral.FontWeight.Bold
	items[#items + 1] = title
	local meta = { span(present(environment, "astral") or "?", DIM) }
	local commit = present(environment, "commit")
	if commit then
		meta[#meta + 1] = span(" · @" .. commit, COMMIT)
	end
	meta[#meta + 1] = span(" · " .. stamp, DIM)
	local x = PADDING + TILE_PADDING / 2 + measure("astral", TITLE_SIZE, astral.FontWeight.Bold) + LABEL_GAP
	local room = WIDTH - PADDING - TILE_PADDING / 2 - x
	local function meta_width()
		local width = 0
		for meta as item do
			width += measure(item.text, META_SIZE)
		end
		return width
	end
	while #meta > 1 and meta_width() > room do
		meta[#meta] = nil
	end
	local meta_top = title_top + (TITLE_SIZE - META_SIZE) * META_BASELINE
	for meta as item do
		items[#items + 1] = text_item(x, meta_top, item.text, META_SIZE, item.color)
		x += measure(item.text, META_SIZE)
	end
end

local function draw_footer(items, environment, top)
	items[#items + 1] = rect(0, top, WIDTH, FOOTER_HEIGHT, 0, FOOTER)
	local label, color = status(environment)
	local y = top + (FOOTER_HEIGHT - META_SIZE * LINE_BOX) / 2
	items[#items + 1] = text_item(ALT_BADGE_ROOM, y, label, META_SIZE, color)
	local jailbreak = present(environment, "jailbreak")
	if jailbreak then
		local x = ALT_BADGE_ROOM + measure(label, META_SIZE)
		items[#items + 1] = text_item(x, y, SEPARATOR .. jailbreak:lower(), META_SIZE, DIM)
	end
end

local function card(environment, stamp)
	local tiles = {}
	for rows(environment) as row do
		local spans = {}
		for row.spans as item do
			if item.text != "" then
				spans[#spans + 1] = item
			end
		end
		tiles[#tiles + 1] = tile(row.label, spans)
	end
	local items = {}
	draw_header(items, environment, stamp)
	local top = HEADER_HEIGHT + PADDING / 2
	for packed(tiles) as row do
		local height = TILE_HEIGHT
		for row as item do
			height = math.max(height, tile_height(item))
		end
		local x = PADDING
		for row as item do
			draw_tile(items, item, x, top, height)
			x += columns_width(item.columns) + GAP
		end
		top += height + GAP
	end
	local footer_top = top - GAP + PADDING
	draw_footer(items, environment, footer_top)
	local height = footer_top + FOOTER_HEIGHT
	table.insert(items, 1, rect(0, 0, WIDTH, height, CARD_RADIUS, CARD))
	return { width = WIDTH, height = height, scale = SCALE, items = items }
end

local function alt_payload(environment)
	local discord = discord_parts(environment)
	local counts = plugin_counts(environment)
	local install = present(environment, "install")
	local fields = {}
	for ALT_FIELDS as pair do
		fields[#fields + 1] = { pair[1], environment[pair[2]] }
	end
	local derived = {
		{ "discord", discord.version },
		{ "channel", discord.channel },
		{ "build", discord.build },
		{ "support", environment.compatibility },
		{ "source", environment.source },
		{ "install", install and (install:gsub("`", "")) },
		{ "device", environment.device_name or environment.device },
		{ "system", environment.system },
		{ "signer", environment.signer },
		{ "binary", environment.binary },
		{ "markers", environment.markers },
		{ "https", environment.https },
		{ "phoenix", environment.phoenix },
		{ "plugins", $"{counts.enabled}/{counts.installed}" },
		{ "plugins_failed", #counts.failed > 0 and counts.failed or nil },
		{ "crash", environment.last_report },
	}
	for derived as pair do
		fields[#fields + 1] = pair
	end
	return fields
end

local function encoded(fields, dropped)
	local parts = {}
	for fields as pair do
		if pair[2] != nil and not dropped[pair[1]] then
			parts[#parts + 1] = astral.json.encode(pair[1]) .. ":" .. astral.json.encode(pair[2])
		end
	end
	return "{" .. table.concat(parts, ",") .. "}"
end

local function alt_text(environment)
	local fields = alt_payload(environment)
	local dropped = {}
	local text = astral.diagnostics.pack(encoded(fields, dropped))
	for ALT_DROP_ORDER as key do
		if utf8.len(text) <= MAX_ALT_TEXT then
			break
		end
		dropped[key] = true
		text = astral.diagnostics.pack(encoded(fields, dropped))
	end
	if utf8.len(text) > MAX_ALT_TEXT then
		text = text:sub(1, utf8.offset(text, MAX_ALT_TEXT + 1) - 1)
	end
	return text
end

local function report(args)
	local environment = astral.diagnostics.environment()
	local files = {}
	local png = astral.image.render(card(environment, astral.time.iso():lower()))
	if png then
		files[#files + 1] = {
			name = CARD_NAME,
			content_type = "image/png",
			description = alt_text(environment),
			data_base64 = astral.base64.encode(png),
		}
	end
	if args.diagnostics == true then
		local zip = astral.diagnostics.archive()
		if zip then
			files[#files + 1] = {
				name = $"astral-diagnostics-{astral.time.now_ms()}.zip",
				content_type = "application/zip",
				data_base64 = astral.base64.encode(zip),
			}
		end
	end
	if #files == 0 then
		return t("FAILED")
	end
	local note = type(args.message) == "string" and args.message:match("^%s*(.-)%s*$") or ""
	return { send = { content = note, files = files } }
end

astral.commands.register({
	name = "debug",
	description = t("COMMAND_DESCRIPTION"),
	options = {
		{ name = "message", description = t("MESSAGE_DESCRIPTION"), type = astral.OptionType.String },
		{ name = "diagnostics", description = t("DIAGNOSTICS_DESCRIPTION"), type = astral.OptionType.Boolean },
	},
	execute = report,
})
