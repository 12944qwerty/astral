local t = astral.i18n.t
local SheetItemType, SheetColor = astral.SheetItemType, astral.SheetColor

local ZIP_EXTENSIONS = {
	zip = true,
	jar = true,
	apk = true,
	ipa = true,
	xpi = true,
	docx = true,
	xlsx = true,
	pptx = true,
	epub = true,
}
local MAX_ROWS = 3
local LABEL_LIMIT = 63
local END_OF_DIRECTORY = "PK\5\6"
local DIRECTORY_ENTRY = 0x02014b50
local END_RECORD_SIZE = 22
local ENTRY_HEADER_SIZE = 46
local TAIL_BYTES = END_RECORD_SIZE + 0xFFFF + 1
local MAX_DIRECTORY_BYTES = 700 * 1024
local REQUEST_TIMEOUT_MS = 30000

local function extension_of(filename)
	return (filename:match("%.([^.]+)$") or ""):lower()
end

local function listable(attachment)
	if type(attachment) ~= "table" or type(attachment.url) ~= "string" or type(attachment.filename) ~= "string" then
		return false
	end
	return ZIP_EXTENSIONS[extension_of(attachment.filename)] or attachment.content_type == "application/zip"
end

local fetched, fetching = {}, {}

local function fetch_message(channel_id, message_id)
	local key = channel_id .. ":" .. message_id
	if fetching[key] then
		return
	end
	fetching[key] = true
	local path = string.format("/channels/%s/messages?around=%s&limit=1", channel_id, message_id)
	astral.discord.request({ method = "GET", path = path }, function(response)
		local ok, list = pcall(astral.json.decode, response.body or "")
		local found = response.ok and ok and type(list) == "table" and list[1] or nil
		if type(found) == "table" and found.id == message_id then
			fetched[key] = found
			astral.ui.refresh()
		end
	end)
end

local function message_of(node)
	if not node.message_id or not node.channel_id then
		return nil
	end
	local cached = astral.discord.raw_message(node.channel_id, node.message_id)
		or fetched[node.channel_id .. ":" .. node.message_id]
	if not cached then
		fetch_message(node.channel_id, node.message_id)
	end
	return cached
end

local function listable_attachments(node)
	local message = message_of(node)
	local found = {}
	for _, attachment in ipairs(message and message.attachments or {}) do
		if listable(attachment) and #found < MAX_ROWS then
			found[#found + 1] = attachment
		end
	end
	return found
end

local function shortened(text, limit)
	if #text <= limit then
		return text
	end
	local cut = text:sub(1, limit - 3)
	while #cut > 0 and cut:byte(#cut) >= 0x80 and cut:byte(#cut) < 0xC0 do
		cut = cut:sub(1, -2)
	end
	if #cut > 0 and cut:byte(#cut) >= 0xC0 then
		cut = cut:sub(1, -2)
	end
	return cut .. "…"
end

local function format_size(bytes)
	if bytes < 1024 then
		return string.format("%d B", bytes)
	elseif bytes < 1024 * 1024 then
		return string.format("%.1f KB", bytes / 1024)
	end
	return string.format("%.1f MB", bytes / (1024 * 1024))
end

local function end_record(tail)
	local position = nil
	local search = #tail - END_RECORD_SIZE + 1
	while search >= 1 do
		if tail:sub(search, search + 3) == END_OF_DIRECTORY then
			position = search
			break
		end
		search = search - 1
	end
	if not position then
		return nil
	end
	local count = string.unpack("<I2", tail, position + 10)
	local size = string.unpack("<I4", tail, position + 12)
	local offset = string.unpack("<I4", tail, position + 16)
	return { count = count, size = size, offset = offset }
end

local function list_entries(directory, count)
	local entries, position = {}, 1
	for _ = 1, count do
		if position + ENTRY_HEADER_SIZE - 1 > #directory then
			return nil
		end
		if string.unpack("<I4", directory, position) ~= DIRECTORY_ENTRY then
			return nil
		end
		local size = string.unpack("<I4", directory, position + 24)
		local name_length = string.unpack("<I2", directory, position + 28)
		local extra_length = string.unpack("<I2", directory, position + 30)
		local comment_length = string.unpack("<I2", directory, position + 32)
		local name = directory:sub(position + ENTRY_HEADER_SIZE, position + ENTRY_HEADER_SIZE + name_length - 1)
		if name:sub(-1) ~= "/" then
			entries[#entries + 1] = { name = name, size = size }
		end
		position = position + ENTRY_HEADER_SIZE + name_length + extra_length + comment_length
	end
	return entries
end

local function body_bytes(response)
	if type(response.body_base64) == "string" then
		return astral.base64.decode(response.body_base64)
	end
	return response.body
end

local function range_start(response)
	local headers = type(response.headers) == "table" and response.headers or {}
	local range = headers["content-range"] or headers["Content-Range"]
	return tonumber(type(range) == "string" and range:match("bytes (%d+)%-") or nil)
end

local function fetch(url, range, done)
	astral.net.request({ url = url, headers = { Range = range }, timeout_ms = REQUEST_TIMEOUT_MS }, function(response)
		local bytes = (response.status == 200 or response.status == 206) and body_bytes(response) or nil
		done(bytes, response.status == 206 and range_start(response) or 0)
	end)
end

local function finish(done, entries)
	if entries then
		done(entries, nil)
	else
		done(nil, "NOT_A_ZIP")
	end
end

local function list_zip(url, done)
	fetch(url, "bytes=-" .. TAIL_BYTES, function(tail, tail_start)
		if not tail then
			return done(nil, "LOAD_FAILED")
		end
		local record = tail_start and end_record(tail)
		if not record then
			return done(nil, "NOT_A_ZIP")
		end
		if record.offset >= tail_start then
			local first = record.offset - tail_start + 1
			return finish(done, list_entries(tail:sub(first, first + record.size - 1), record.count))
		end
		if record.size > MAX_DIRECTORY_BYTES then
			return done(nil, "LOAD_FAILED")
		end
		local range = string.format("bytes=%d-%d", record.offset, record.offset + record.size - 1)
		fetch(url, range, function(directory)
			finish(done, directory and list_entries(directory, record.count))
		end)
	end)
end

local function sheet_items(entries, failure)
	if failure then
		return { { type = SheetItemType.Text, text = t(failure), color = SheetColor.Muted } }
	end
	if not entries then
		return { { type = SheetItemType.Text, text = t("LOADING"), color = SheetColor.Muted } }
	end
	if #entries == 0 then
		return { { type = SheetItemType.Text, text = t("EMPTY_ZIP"), color = SheetColor.Muted } }
	end
	local items =
		{ { type = SheetItemType.Text, text = t("FILE_COUNT", { count = #entries }), color = SheetColor.Muted } }
	for _, entry in ipairs(entries) do
		items[#items + 1] = {
			type = SheetItemType.Row,
			items = {
				{ type = SheetItemType.Text, text = entry.name, grow = true },
				{ type = SheetItemType.Text, text = format_size(entry.size), color = SheetColor.Muted },
			},
		}
	end
	return items
end

local function open_preview(attachment)
	local sheet = astral.ui.sheet(
		{ title = attachment.filename, items = sheet_items(nil, nil), expanded = true },
		function() end
	)
	list_zip(attachment.url, function(entries, failure)
		sheet:update({ title = attachment.filename, items = sheet_items(entries, failure), expanded = true })
	end)
end

for index = 1, MAX_ROWS do
	astral.ui.message_action(t("PREVIEW_FILE", { name = "" }), function(node)
		local attachment = listable_attachments(node)[index]
		if attachment then
			open_preview(attachment)
		end
	end, {
		icon = "res://ic_mana_folder",
		when = function(node)
			local attachment = listable_attachments(node)[index]
			return attachment and shortened(t("PREVIEW_FILE", { name = attachment.filename }), LABEL_LIMIT) or false
		end,
	})
end
