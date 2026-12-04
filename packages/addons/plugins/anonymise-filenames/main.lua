local RANDOM_CHARACTERS = "0123456789bdfhjkmnpqrstvwxz"
local DEFAULT_NAME = "image"
local t = astral.i18n.t

local section = astral.settings.section(t("METHOD"))
section:switch("anonymise", t("ANONYMISE_BY_DEFAULT"), true, t("ANONYMISE_BY_DEFAULT_SUBTITLE"))
section:choice("method", t("METHOD"), {
	astral.settings.option("random", t("METHOD_RANDOM")),
	astral.settings.option("consistent", t("METHOD_CONSISTENT")),
	astral.settings.option("timestamp", t("METHOD_TIMESTAMP")),
}, "random")
astral.settings.number("length", t("LENGTH"), { min = 1, max = 32, step = 1, default = 7, section = t("METHOD") })
section:text("name", t("FILE_NAME"), DEFAULT_NAME, { subtitle = t("FILE_NAME_SUBTITLE"), max_length = 64 })

local function extension(filename)
	local tarball = filename:match("(%.tar%.%w+)$")
	return tarball or filename:match("(%.[^.]*)$") or ""
end

local function random_name(length)
	local characters = {}
	for index = 1, length do
		local at = math.random(#RANDOM_CHARACTERS)
		characters[index] = RANDOM_CHARACTERS:sub(at, at)
	end
	return table.concat(characters)
end

local function anonymise(filename)
	local method = astral.settings.get("method", "random")
	local suffix = extension(filename)
	if method == "consistent" then
		local name = tostring(astral.settings.get("name", DEFAULT_NAME) or ""):match("^%s*(.-)%s*$")
		return (name != "" and name or DEFAULT_NAME) .. suffix
	elseif method == "timestamp" then
		return tostring(astral.time.now_ms()) .. suffix
	end
	local length = math.floor(tonumber(astral.settings.get("length", 7)) or 7)
	return random_name(math.max(1, math.min(32, length))) .. suffix
end

local renamed = {}
local choices = {}
local open_draft

local ROW_BACKGROUND = 0x14979E9F
local LABEL_COLOR = 0xFFF2F3F5
local ICON_COLOR = 0xFFB5BAC1
local CHECK_ON = 0xFF5865F2
local CHECK_BORDER = 0xFF4E5058

local function anonymised(index)
	local choice = index and choices[index]
	if choice == nil then
		return astral.settings.get("anonymise", true) == true
	end
	return choice
end

astral.ui.patch({ id = "draft-sheet-remove-" }, function(node)
	if open_draft != node.key then
		open_draft = node.key
		astral.time.after(0, astral.ui.refresh)
	end
	return nil
end)

astral.ui.insert({ id = "draft-sheet-spoiler", path = "^" }, function()
	if not open_draft then
		return nil
	end
	local on = anonymised(open_draft)
	return {
		type = astral.InsertNodeType.View,
		row = true,
		fill = true,
		align = astral.Align.Center,
		margin = { 0, 12, 0, 0 },
		padding = { 12, 10, 12, 10 },
		radius = 12,
		background = ROW_BACKGROUND,
		action = "toggle",
		label = t("ANONYMISE_FILE_NAME"),
		children = {
			{
				type = astral.InsertNodeType.Image,
				icon = on and "res://ic_mana_eye_slash" or "res://ic_mana_eye",
				width = 24,
				height = 24,
				color = ICON_COLOR,
				margin = { 4, 0, 16, 0 },
			},
			{
				type = astral.InsertNodeType.View,
				fill = true,
				children = {
					{ type = astral.InsertNodeType.Text, text = t("ANONYMISE_FILE_NAME"), size = 16, weight = 500, color = LABEL_COLOR },
					{
						type = astral.InsertNodeType.Text,
						text = on and t("USING_ANONYMOUS_NAME") or t("USING_ORIGINAL_NAME"),
						size = 12,
						color = ICON_COLOR,
					},
				},
			},
			{
				type = astral.InsertNodeType.View,
				row = true,
				justify = astral.Justify.Center,
				width = 24,
				height = 24,
				radius = 4,
				fixed = true,
				background = on and CHECK_ON or CHECK_BORDER,
				children = on and {
					{ type = astral.InsertNodeType.Image, icon = "res://ic_mana_checkmark_large", width = 18, height = 18, color = 0xFFFFFFFF },
				} or nil,
			},
		},
	}
end, function()
	if open_draft then
		choices[open_draft] = not anonymised(open_draft)
		astral.ui.refresh()
	end
end)

local function rename_all(list)
	local changed = false
	for position, file in ipairs(type(list) == "table" and list or {}) do
		if type(file) == "table" and type(file.filename) == "string" and anonymised(tostring(position)) then
			local key = file.uploaded_filename or file.id or file.filename
			renamed[key] = renamed[key] or anonymise(file.filename)
			file.filename = renamed[key]
			changed = true
		end
	end
	return changed
end

local function rewrite(field)
	return function(request)
		if not tostring(request.headers["content-type"] or ""):find("application/json", 1, true) then
			return nil
		end
		local body = astral.json.decode(request.body)
		if type(body) != "table" or not rename_all(body[field]) then
			return nil
		end
		return { body = astral.json.encode(body) }
	end
end

astral.net.intercept({ method = "POST", path = "^/api/v%d+/channels/%d+/attachments$", request = rewrite("files") })
local rename_attachments = rewrite("attachments")

astral.net.intercept({
	method = "POST",
	path = "^/api/v%d+/channels/%d+/messages$",
	request = function(request)
		local result = rename_attachments(request)
		choices = {}
		open_draft = nil
		return result
	end,
})
