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

function M.apply(text, options)
	if not options.themes then
		return nil
	end
	return M.personal_theme(text)
end

return M
