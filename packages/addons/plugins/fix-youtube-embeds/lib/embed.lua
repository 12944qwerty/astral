return [[
(function () {
  if (window.top === window || location.pathname.indexOf('/embed/') !== 0) return;
  if (!/[?&]astral_fix=1(&|$)/.test(location.search)) return;
  if (document.referrer.indexOf(location.origin + '/') !== 0) {
    location.replace(location.href);
    return;
  }
  var page = location.origin + '/';
  var ancestors = {length: 1, 0: location.origin, item: function () { return location.origin; }, contains: function (origin) { return origin === location.origin; }};
  try { Object.defineProperty(Document.prototype, 'referrer', {get: function () { return page; }, configurable: true}); } catch (error) {}
  try { Object.defineProperty(Location.prototype, 'ancestorOrigins', {get: function () { return ancestors; }, configurable: true}); } catch (error) {}
})();
]]
