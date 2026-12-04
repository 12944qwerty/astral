astral.ui.style_text(function(node)
	if node.kind != astral.TextKind.Typing then
		return nil
	end
	return { still = true }
end)
