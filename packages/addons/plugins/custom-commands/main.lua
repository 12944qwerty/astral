local STORAGE_KEY = "commands"
local DESCRIPTION_LIMIT = 100
local MEDIA_LIMIT = 360 * 1024
local MAX_ATTACHMENTS = 10
local KILOBYTE = 1024
local MEDIA_EXTENSIONS = { "png", "jpg", "jpeg", "gif", "webp", "heic", "mp4", "mov", "m4v", "webm" }
local EPHEMERAL = "ephemeral"
local DISCORD_COMMANDS = {
	ban = true,
	kick = true,
	me = true,
	msg = true,
	nick = true,
	shrug = true,
	spoiler = true,
	tableflip = true,
	thread = true,
	timeout = true,
	tts = true,
	unflip = true,
}
local t = astral.i18n.t

local function unquoted(text)
	return (text:gsub("'({{)'", "%1"):gsub("'(}})'", "%1"))
end

local function media_of(command)
	if type(command.files) == "table" then
		return command.files
	end
	return command.media and { command.media } or {}
end

local function media_bytes(files)
	local total = 0
	for _, file in ipairs(files) do
		total += #file.data * 3 // 4
	end
	return total
end

local function saved()
	local list = astral.storage.get(STORAGE_KEY)
	return type(list) == "table" and list or {}
end

local function store(list)
	astral.storage.set(STORAGE_KEY, list)
end

local function find(list, name)
	for index, command in ipairs(list) do
		if command.name == name then
			return index, command
		end
	end
	return nil
end

local function arguments(response)
	local found, order = {}, {}
	for inside in tostring(response or ""):gmatch("{{(.-)}}") do
		local name, default = inside:match("^%s*([%w_-]+)%s*=%s*(.-)%s*$")
		name = name or inside:match("^%s*([%w_-]+)%s*$")
		if name and not found[name] then
			found[name] = { name = name:lower(), default = default }
			order[#order + 1] = found[name]
		end
	end
	return order
end

local function fill(response, values)
	local text = tostring(response or ""):gsub("{{(.-)}}", function(inside)
		local name, default = inside:match("^%s*([%w_-]+)%s*=%s*(.-)%s*$")
		name = name or inside:match("^%s*([%w_-]+)%s*$")
		if not name then
			return $"\{\{{inside}}}"
		end
		local value = values[name:lower()]
		if value == nil or value == "" then
			return default or ""
		end
		return tostring(value)
	end)
	return (text:gsub("\\n", "\n"))
end

local function validate(command, list, original)
	if not tostring(command.name or ""):match("^[a-z0-9_-]+$") or #command.name > 32 then
		return t("INVALID_NAME")
	end
	if command.name != original and find(list, command.name) then
		return t("DUPLICATE_NAME")
	end
	if DISCORD_COMMANDS[command.name] then
		return t("NAME_TAKEN_BY_DISCORD")
	end
	if #(command.description or "") > DESCRIPTION_LIMIT then
		return t("DESCRIPTION_TOO_LONG", { max = DESCRIPTION_LIMIT })
	end
	if (command.response or "") == "" and #media_of(command) == 0 then
		return t("EMPTY_COMMAND")
	end
	for _, argument in ipairs(arguments(command.response)) do
		if argument.name == EPHEMERAL then
			return t("RESERVED_ARGUMENT")
		end
	end
	return nil
end

local function register(command)
	local options = {}
	for _, argument in ipairs(arguments(command.response)) do
		options[#options + 1] = {
			name = argument.name,
			description = argument.name,
			type = astral.OptionType.String,
			required = argument.default == nil,
		}
	end
	table.sort(options, |left, right| -> left.required and not right.required)
	options[#options + 1] = {
		name = EPHEMERAL,
		description = t("EPHEMERAL_DESCRIPTION"),
		type = astral.OptionType.Boolean,
		required = false,
	}
	local description = command.description != "" and command.description
		or t("DEFAULT_DESCRIPTION", { name = command.name })
	astral.commands.register({
		name = command.name,
		description = description:sub(1, DESCRIPTION_LIMIT),
		options = options,
		execute = function(values)
			local text = fill(command.response, values)
			local files = media_of(command)
			if values[EPHEMERAL] then
				if #files > 0 then
					return t("EPHEMERAL_WITH_ATTACHMENTS")
				end
				return text
			end
			local send = { content = text }
			if #files > 0 then
				send.files = {}
				for _, file in ipairs(files) do
					send.files[#send.files + 1] = {
						name = file.name,
						data = astral.base64.decode(file.data),
						content_type = file.content_type,
					}
				end
			end
			return { send = send }
		end,
	})
end

for _, command in ipairs(saved()) do
	register(command)
end

local function content_type(name)
	local extension = tostring(name):match("%.([%w]+)$")
	extension = extension and extension:lower() or ""
	local video = { mp4 = "video/mp4", mov = "video/quicktime", m4v = "video/x-m4v", webm = "video/webm" }
	if video[extension] then
		return video[extension]
	end
	return extension == "jpg" and "image/jpeg" or $"image/{extension}"
end

local open_list

local function open_editor(original)
	local list = saved()
	local _, existing = find(list, original or "")
	local draft = {
		name = existing and existing.name or "",
		description = existing and existing.description or "",
		response = existing and existing.response or "",
		files = existing and table.move(media_of(existing), 1, #media_of(existing), 1, {}) or {},
	}
	local sheet
	local function items(message)
		local list_items = {
			{
				type = astral.SheetItemType.Heading,
				text = original and t("EDIT_COMMAND_LABEL", { name = original }) or t("CREATE_COMMAND"),
			},
			{
				type = astral.SheetItemType.Text,
				text = t("COMMAND_NAME") .. (draft.name != "" and ($": /{draft.name}") or ""),
			},
			{
				type = astral.SheetItemType.Input,
				action = "name",
				value = draft.name,
				placeholder = t("COMMAND_NAME_PLACEHOLDER"),
				submit_label = t("COMMAND_NAME"),
			},
			{
				type = astral.SheetItemType.Text,
				text = t("DESCRIPTION_OPTIONAL") .. (draft.description != "" and ($": {draft.description}") or ""),
			},
			{
				type = astral.SheetItemType.Input,
				action = "description",
				value = draft.description,
				placeholder = t("DESCRIPTION_PLACEHOLDER"),
				submit_label = t("DESCRIPTION_OPTIONAL"),
			},
			{ type = astral.SheetItemType.Text, text = t("RESPONSE") },
			{
				type = astral.SheetItemType.Code,
				text = draft.response != "" and draft.response or unquoted(t("RESPONSE_PLACEHOLDER")),
			},
			{
				type = astral.SheetItemType.Input,
				action = "response",
				value = draft.response,
				placeholder = unquoted(t("RESPONSE_PLACEHOLDER")),
				submit_label = t("RESPONSE"),
			},
			{ type = astral.SheetItemType.Text, text = unquoted(t("RESPONSE_HELP")) },
		}
		local names = {}
		for _position, argument in ipairs(arguments(draft.response)) do
			names[#names + 1] = argument.name
		end
		if #names > 0 then
			list_items[#list_items + 1] =
				{ type = astral.SheetItemType.Text, text = t("ARGUMENTS", { names = table.concat(names, ", ") }) }
		end
		if #draft.files > 0 then
			list_items[#list_items + 1] =
				{ type = astral.SheetItemType.Heading, text = t("ATTACHMENT_COUNT", { count = #draft.files }) }
		end
		for index, file in ipairs(draft.files) do
			local kind = file.content_type:sub(1, 6) == "video/" and t("MEDIA_VIDEO") or t("MEDIA_IMAGE")
			local size = math.max(1, #file.data * 3 // 4 // KILOBYTE)
			list_items[#list_items + 1] = {
				type = astral.SheetItemType.Row,
				action = $"remove-media:{index}",
				background = 0x1FFFFFFF,
				radius = 12,
				padding = 12,
				items = {
					{ type = astral.SheetItemType.Text, text = file.name, bold = true, grow = true, lines = 1 },
					{
						type = astral.SheetItemType.Text,
						text = t("MEDIA_DETAILS", { kind = kind, size = size }),
						color = astral.SheetColor.Muted,
					},
					{ type = astral.SheetItemType.Text, text = "✕", color = astral.SheetColor.Muted },
				},
			}
		end
		local buttons = {
			{ label = t("ATTACH_MEDIA"), action = "attach", disabled = #draft.files >= MAX_ATTACHMENTS },
			{ label = t("SAVE_COMMAND"), action = "save", style = astral.ButtonStyle.Primary },
		}
		if original then
			buttons[#buttons + 1] = { label = t("DELETE"), action = "delete", style = astral.ButtonStyle.Danger }
		end
		list_items[#list_items + 1] = { type = astral.SheetItemType.Buttons, buttons = buttons }
		if message then
			list_items[#list_items + 1] = { type = astral.SheetItemType.Text, text = message }
		end
		return list_items
	end
	local function refresh(message)
		sheet:update({ title = t("PLUGIN_NAME"), items = items(message), expanded = true })
	end
	sheet = astral.ui.sheet({ title = t("PLUGIN_NAME"), items = items(), expanded = true }, function(action, value)
		if action == "name" then
			draft.name = tostring(value):lower():gsub("^/", "")
			refresh()
		elseif action == "description" or action == "response" then
			draft[action] = tostring(value)
			refresh()
		elseif action:match("^remove%-media:%d+$") then
			table.remove(draft.files, tonumber(action:match("%d+$")))
			refresh()
		elseif action == "attach" then
			if #draft.files >= MAX_ATTACHMENTS then
				refresh(t("TOO_MANY_ATTACHMENTS", { max = MAX_ATTACHMENTS }))
				return
			end
			astral.files.pick(MEDIA_EXTENSIONS, function(file, reason)
				if not file then
					if reason and reason != "cancelled" then
						refresh(t("MEDIA_UNAVAILABLE"))
					end
					return
				end
				if media_bytes(draft.files) + #file.data > MEDIA_LIMIT then
					refresh(t("MEDIA_TOO_LARGE"))
					return
				end
				draft.files[#draft.files + 1] =
					{ name = file.name, data = astral.base64.encode(file.data), content_type = content_type(file.name) }
				refresh()
			end)
		elseif action == "save" then
			local current = saved()
			local problem = validate(draft, current, original)
			if problem then
				refresh(problem)
				return
			end
			local index = original and find(current, original)
			if index then
				current[index] = draft
			else
				current[#current + 1] = draft
			end
			if original and original != draft.name then
				astral.commands.unregister(original)
			end
			local ok = pcall(store, current)
			if not ok then
				refresh(t("SAVE_FAILED"))
				return
			end
			register(draft)
			sheet:close()
			astral.ui.toast(t("PLUGIN_NAME"), t("COMMAND_SAVED", { name = draft.name }))
		elseif action == "delete" then
			astral.ui.confirm({
				title = t("DELETE_COMMAND"),
				message = t("DELETE_COMMAND_BODY", { name = original }),
				confirm = t("DELETE"),
				destructive = true,
			}, function(confirmed)
				if not confirmed then
					return
				end
				local current = saved()
				local index = find(current, original)
				if index then
					table.remove(current, index)
					store(current)
				end
				astral.commands.unregister(original)
				sheet:close()
			end)
		end
	end)
end

open_list = function()
	local items = {
		{ type = astral.SheetItemType.Text, text = t("SETTINGS_INTRO") },
		{ type = astral.SheetItemType.Heading, text = t("REGISTERED_COMMANDS") },
	}
	for _, command in ipairs(saved()) do
		items[#items + 1] = {
			type = astral.SheetItemType.Row,
			action = $"edit:{command.name}",
			items = {
				{ type = astral.SheetItemType.Text, text = t("COMMAND_TITLE", { name = command.name }) },
			},
		}
	end
	items[#items + 1] = {
		type = astral.SheetItemType.Buttons,
		buttons = { { label = t("CREATE_COMMAND"), action = "create", style = astral.ButtonStyle.Primary } },
	}
	local sheet
	sheet = astral.ui.sheet({ title = t("PLUGIN_NAME"), items = items, expanded = true }, function(action)
		local name = tostring(action):match("^edit:(.+)$")
		if name or action == "create" then
			sheet:close()
			open_editor(name)
		end
	end)
end

astral.settings.button("manage", t("REGISTERED_COMMANDS"), open_list, { subtitle = t("SETTINGS_INTRO") })
