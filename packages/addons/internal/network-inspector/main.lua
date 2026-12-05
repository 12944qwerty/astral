local t = astral.i18n.t
local b = astral.ui.build

local SHOWN_REQUESTS = 100
local API_MARKER = "/api/"
local DETAIL_HEIGHT = 160

local function request_path(url)
	local start = url:find(API_MARKER, 1, true)
	return start and url:sub(start + #API_MARKER - 1) or url
end

local function request_summary(entry)
	local details = { entry.status and tostring(entry.status) or t("PENDING") }
	if entry.duration_ms then
		table.insert(details, $"{entry.duration_ms} ms")
	end
	if entry.outcome and entry.outcome != "" then
		table.insert(details, entry.outcome)
	end
	return table.concat(details, " · ")
end

local function pretty(value)
	if value == nil then
		return ""
	end
	return type(value) == "string" and value or astral.json.encode(value)
end

local function newest(entries)
	local shown = {}
	for index = #entries, math.max(1, #entries - SHOWN_REQUESTS + 1), -1 do
		table.insert(shown, entries[index])
	end
	return shown
end

local function request_row(entry)
	return b.column({ action = $"open:{entry.id}" }, {
		b.text($"{entry.method} {request_path(entry.url)}", { bold = true, lines = 2 }),
		b.text(request_summary(entry), { color = astral.SheetColor.Muted, size = 12 }),
	})
end

local function detail_block(title, value)
	local text = pretty(value)
	if text == "" then
		return false
	end
	return b.column({}, { b.heading(title), b.code(text, { height = DETAIL_HEIGHT }) })
end

local function list_items(entries)
	if #entries == 0 then
		return { b.text(t("EMPTY")) }
	end
	local items = {}
	for newest(entries) as entry do
		table.insert(items, request_row(entry))
	end
	return items
end

local function detail_items(entry)
	return {
		b.text($"{entry.method} {entry.url}", { bold = true }),
		b.text(request_summary(entry)),
		detail_block(t("REQUEST_HEADERS"), entry.request_headers),
		detail_block(t("REQUEST_BODY"), entry.request),
		detail_block(t("RESPONSE_HEADERS"), entry.response_headers),
		detail_block(t("RESPONSE_BODY"), entry.response),
	}
end

local function selected_entry(state)
	for state.entries as entry do
		if tostring(entry.id) == state.selected then
			return entry
		end
	end
end

local function render(state)
	local entry = state.selected and selected_entry(state)
	if entry then
		return { title = request_path(entry.url), expanded = true, items = detail_items(entry), footer = { b.button(t("BACK"), "back") } }
	end
	return {
		title = t("REQUESTS"),
		expanded = true,
		items = list_items(state.entries),
		footer = {
			b.buttons({
				{ label = t("REFRESH"), action = "refresh" },
				{ label = t("CLEAR"), action = "clear", style = astral.ButtonStyle.Danger },
			}),
		},
	}
end

local function open_requests()
	astral.ui.mount(render, { entries = astral.client.network_requests() }, {
		open = |_, _, id| -> { selected = id },
		back = || -> { selected = false },
		refresh = || -> { entries = astral.client.network_requests() },
		clear = function()
			astral.client.clear_network()
			return { entries = {}, selected = false }
		end,
	})
end

local recording = astral.settings.switch("record", t("RECORD"), false, { subtitle = t("RECORD_SUBTITLE") })
astral.client.set_network_recording(recording)
astral.settings.on_change("record", function(value)
	astral.client.set_network_recording(value == true)
end)
astral.settings.button("requests", t("REQUESTS"), open_requests, { subtitle = t("REQUESTS_SUBTITLE") })
