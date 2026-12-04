local t = astral.i18n.t

local STORE = "collections"
local MAX_NAME = 32
local GRID_COLUMNS = 3
local TILE_SIZE = 108
local BUTTON_BACKGROUND = 0x1FFFFFFF
local ICON_SIZE = 20
local ICON_COLOR = 0xFFB5BAC1

local function clean_name(name)
	local trimmed = tostring(name or ""):gsub("%s+", " "):match("^%s*(.-)%s*$") or ""
	trimmed = trimmed:sub(1, MAX_NAME)
	return trimmed != "" and trimmed or nil
end

local function collections()
	local stored = astral.storage.get(STORE)
	local valid = {}
	for _, collection in ipairs(type(stored) == "table" and stored or {}) do
		if type(collection) == "table" and type(collection.name) == "string" and type(collection.gifs) == "table" then
			valid[#valid + 1] = collection
		end
	end
	return valid
end

local function find(list, name)
	local key = name:lower()
	for index, collection in ipairs(list) do
		if collection.name:lower() == key then
			return collection, index
		end
	end
	return nil, nil
end

local function toggle(name, src)
	local list = collections()
	local collection = find(list, name)
	if not collection then
		collection = { name = name, gifs = {} }
		list[#list + 1] = collection
	end
	for index, gif in ipairs(collection.gifs) do
		if gif == src then
			table.remove(collection.gifs, index)
			astral.storage.set(STORE, list)
			return false
		end
	end
	table.insert(collection.gifs, 1, src)
	astral.storage.set(STORE, list)
	return true
end

local function create(name)
	local list = collections()
	if find(list, name) then
		return false
	end
	list[#list + 1] = { name = name, gifs = {} }
	astral.storage.set(STORE, list)
	return true
end

local function delete(name)
	local list = collections()
	local _, index = find(list, name)
	if index then
		table.remove(list, index)
		astral.storage.set(STORE, list)
	end
end

local function collection_rows(prefix, hold_prefix)
	local items = {}
	for index, collection in ipairs(collections()) do
		items[#items + 1] = {
			type = astral.SheetItemType.Row,
			background = BUTTON_BACKGROUND,
			radius = 12,
			padding = 14,
			action = prefix .. index,
			long_action = hold_prefix and hold_prefix .. index,
			items = {
				{ type = astral.SheetItemType.Text, text = collection.name, bold = true, grow = true },
				{
					type = astral.SheetItemType.Text,
					text = t("GIF_COUNT", { count = #collection.gifs }),
					color = astral.SheetColor.Muted,
				},
			},
		}
	end
	return items
end

local function note(text)
	return { type = astral.SheetItemType.Text, text = text, color = astral.SheetColor.Muted, size = 13 }
end

local function gif_grid(gifs)
	local items = {}
	for index, src in ipairs(gifs) do
		if (index - 1) % GRID_COLUMNS == 0 then
			items[#items + 1] = { type = astral.SheetItemType.Row, spacing = 6, items = {} }
		end
		local tiles = items[#items].items
		tiles[#tiles + 1] = {
			type = astral.SheetItemType.Image,
			url = src,
			width = TILE_SIZE,
			height = TILE_SIZE,
			fit = "cover",
			radius = 8,
			action = $"gif:{index}",
			long_action = $"remove:{index}",
		}
	end
	return items
end

local function send(channel_id, src)
	astral.discord.request({
		method = "POST",
		path = $"/channels/{channel_id}/messages",
		body = { content = src },
	}, function(response)
		if not (response and response.ok) then
			astral.toasts.error(src)
		end
	end)
end

local open_collections

local function collection_sheet(collection, editing)
	local items = gif_grid(collection.gifs)
	if #items == 0 then
		items[1] = note(t("EMPTY_COLLECTION"))
	else
		table.insert(items, 1, note(t(editing and "TAP_TO_REMOVE" or "HOLD_TO_REMOVE")))
	end
	local buttons = {
		{ label = editing and t("DONE") or t("EDIT"), action = "edit", style = astral.ButtonStyle.Secondary },
		{ label = t("DELETE"), action = "delete", style = astral.ButtonStyle.Danger },
	}
	return {
		title = collection.name,
		expanded = true,
		items = items,
		footer = { { type = astral.SheetItemType.Buttons, direction = astral.Direction.Row, buttons = buttons } },
	}
end

local function open_collection(name, channel_id)
	local collection = find(collections(), name)
	if not collection then
		return
	end
	local editing = false
	local sheet
	sheet = astral.ui.sheet(collection_sheet(collection, editing), function(action)
		local index = tonumber(action:match("^gif:(%d+)$") or action:match("^remove:(%d+)$"))
		local src = index and collection.gifs[index]
		if src and (editing or action:find("^remove:")) then
			toggle(collection.name, src)
			collection = find(collections(), name) or collection
			sheet:update(collection_sheet(collection, editing))
		elseif src and channel_id then
			send(channel_id, src)
			sheet:close()
			astral.ui.dismiss()
		elseif action == "edit" then
			editing = not editing
			sheet:update(collection_sheet(collection, editing))
		elseif action == "delete" then
			sheet:close()
			astral.ui.confirm({
				title = t("DELETE_COLLECTION", { name = collection.name }),
				message = t("DELETE_COLLECTION_BODY"),
				confirm = t("DELETE"),
				destructive = true,
			}, function(accepted)
				if accepted then
					delete(collection.name)
				end
				open_collections(channel_id)
			end)
		end
	end)
end

local function collections_sheet()
	local items = collection_rows("open:", "delete:")
	if #items == 0 then
		items[1] = note(t("EMPTY"))
	else
		table.insert(items, 1, note(t("HOLD_TO_DELETE")))
	end
	return {
		title = t("COLLECTIONS"),
		items = items,
		footer = {
			{
				type = astral.SheetItemType.Input,
				placeholder = t("NEW_COLLECTION_PLACEHOLDER"),
				submit_label = t("CREATE"),
				action = "create",
			},
		},
	}
end

function open_collections(channel_id)
	local sheet
	sheet = astral.ui.sheet(collections_sheet(), function(action, value)
		local open = tonumber(action:match("^open:(%d+)$"))
		local held = tonumber(action:match("^delete:(%d+)$"))
		local collection = collections()[open or held or 0]
		if open and collection then
			sheet:close()
			open_collection(collection.name, channel_id)
		elseif held and collection then
			sheet:close()
			astral.ui.confirm({
				title = t("DELETE_COLLECTION", { name = collection.name }),
				message = t("DELETE_COLLECTION_BODY"),
				confirm = t("DELETE"),
				destructive = true,
			}, function(accepted)
				if accepted then
					delete(collection.name)
				end
				open_collections(channel_id)
			end)
		elseif action == "create" then
			local name = clean_name(value)
			if name and create(name) then
				sheet:update(collections_sheet())
			end
		end
	end)
end

local function choose_collection(src)
	local items = collection_rows("add:")
	if #items == 0 then
		items[1] = note(t("NO_COLLECTIONS"))
	end
	local sheet
	sheet = astral.ui.sheet({
		title = t("ADD_TO_COLLECTION"),
		items = items,
		footer = {
			{
				type = astral.SheetItemType.Input,
				placeholder = t("NEW_COLLECTION_PLACEHOLDER"),
				submit_label = t("CREATE"),
				action = "create",
			},
		},
	}, function(action, value)
		local index = tonumber(action:match("^add:(%d+)$"))
		local existing = index and collections()[index]
		local name = existing and existing.name or (action == "create" and clean_name(value)) or nil
		if not name then
			return
		end
		local added = toggle(name, src)
		astral.ui.toast(t(added and "ADDED_TO" or "REMOVED_FROM", { name = name }))
		sheet:close()
	end)
end

local function current_gif()
	return astral.ui.media_under("gif-sheet")[1]
end

astral.ui.insert({ id = "gif-sheet-copy-link", path = "^" }, function()
	if not current_gif() then
		return nil
	end
	return {
		type = astral.InsertNodeType.View,
		row = true,
		fill = true,
		justify = astral.Justify.Center,
		align = astral.Align.Center,
		height = 44,
		radius = 8,
		background = BUTTON_BACKGROUND,
		action = "add",
		children = {
			{ type = astral.InsertNodeType.Text, text = t("ADD_TO_COLLECTION"), size = 15, weight = 600 },
		},
	}
end, function()
	local src = current_gif()
	if src then
		choose_collection(src)
	end
end)

astral.ui.insert({ id = "gif-favorites-search-open", path = ">" }, function()
	return {
		type = astral.InsertNodeType.View,
		row = true,
		position = astral.InsertPosition.Start,
		align = astral.Align.Center,
		justify = astral.Justify.Center,
		width = 28,
		height = 28,
		fixed = true,
		margin = { 0, 0, 12, 0 },
		action = "collections",
		children = {
			{
				type = astral.InsertNodeType.Image,
				icon = "res://ic_mana_folder",
				width = ICON_SIZE,
				height = ICON_SIZE,
				color = ICON_COLOR,
			},
		},
	}
end, function(node)
	open_collections(node.channel_id)
end)
