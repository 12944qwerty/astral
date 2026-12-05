local patches = {}
astral = {
	ui = {
		patch = function(selector, patcher)
			patches[#patches + 1] = { selector = selector, patcher = patcher }
		end,
	},
}
dofile(arg[1])

assert(#patches == 2)
assert(patches[1].selector.id == "composer.attachments" and patches[1].selector.path == "^^")
assert(patches[2].selector.id == "composer.attachments" and patches[2].selector.path == "^^^")
for _, patch in ipairs(patches) do
	assert(patch.patcher({ id = "composer.attachments" }).reverse == true)
end

print("left-handed-mode ok")
