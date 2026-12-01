local M = {}

function M.personal_theme(text)
	local updated, guilds_changed = astral.protobuf.set_bool_path(text, { 3, 1, 2, 13 })
	if not updated then
		return nil
	end
	local with_appearance, appearance_changed, has_appearance = astral.protobuf.set_bool_path(updated, { 13, 14 })
	if not with_appearance then
		return nil
	end
	if not has_appearance then
		with_appearance = with_appearance .. string.char(106, 2, 112, 1)
		appearance_changed = true
	end
	return (guilds_changed or appearance_changed) and with_appearance or nil
end

function M.hide_activity_cards(text)
	local updated, changed = astral.protobuf.set_bool_path(text, { 13, 10, 1 }, { create = true })
	if not updated then
		return nil
	end
	return changed and updated or nil
end

function M.apply(text, options)
	local current, changed = text, false
	if options.themes then
		local themed = M.personal_theme(current)
		if themed then
			current, changed = themed, true
		end
	end
	if options.cards then
		local hidden = M.hide_activity_cards(current)
		if hidden then
			current, changed = hidden, true
		end
	end
	return changed and current or nil
end

return M
