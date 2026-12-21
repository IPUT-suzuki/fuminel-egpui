const $ = (s) => document.querySelector(s)
const pages = await fetch('pages.json').then((r) => r.json())
const favorites = new Set(
  JSON.parse(localStorage.getItem('egpui.favorites') || '[]'),
)
const frame = $('iframe')
let current,
  saved = false,
  dark = localStorage.getItem('egpui.theme') !== 'light',
  failed = false
function drawer(open) {
  document.body.classList.toggle('open', open)
  $('#drawer').setAttribute('aria-expanded', open)
}
function wide(active) {
  document.body.classList.toggle('wide', active)
  $('#expand').setAttribute('aria-pressed', active)
  $('#expand').title = active ? '元の幅に戻す' : '表示を広げる'
  $('#expand').setAttribute('aria-label', $('#expand').title)
}
function list() {
  const nav = $('nav')
  const query = $('#search').value.trim().toLowerCase()
  const shown = pages.filter(
    (p) =>
      (!saved || favorites.has(p.slug)) &&
      (p.name + ' ' + p.slug).toLowerCase().includes(query),
  )
  nav.replaceChildren()
  for (const page of shown) {
    const a = document.createElement('a')
    a.href = '#' + page.slug
    a.textContent = page.name
    if (page === current) a.setAttribute('aria-current', 'page')
    if (favorites.has(page.slug)) a.className = 'favorite'
    a.onclick = () => drawer(false)
    nav.append(a)
  }
  if (!shown.length)
    nav.textContent =
      saved && !favorites.size ? '☆ で部品を追加できます' : '見つかりません'
  for (const [id, active, count, label] of [
    ['all', !saved, pages.length, 'すべて'],
    ['saved', saved, favorites.size, 'お気に入り'],
  ]) {
    $('#' + id).textContent = label + ' ' + count
    $('#' + id).setAttribute('aria-pressed', active)
  }
  const pinned = favorites.has(current.slug)
  $('#star').textContent = pinned ? '★' : '☆'
  $('#star').setAttribute(
    'aria-label',
    pinned ? 'お気に入りから削除' : 'お気に入りに追加',
  )
  $('#star').setAttribute('aria-pressed', pinned)
  const order = shown.includes(current) && shown.length > 1 ? shown : pages
  const i = order.indexOf(current)
  for (const [id, step] of [
    ['prev', -1],
    ['next', 1],
  ]) {
    const target = order[(i + step + order.length) % order.length]
    $('#' + id).href = '#' + target.slug
    $('#' + id).textContent =
      step < 0 ? '←  ' + target.name : target.name + '  →'
  }
}
function mode(code) {
  $('#stage').classList.toggle('covered', code)
  $('pre').hidden = !code
  $('#copy').hidden = !code
  $('#reset').hidden = code
  $('#demo').setAttribute('aria-pressed', !code)
  $('#code').setAttribute('aria-pressed', code)
}
function render(reset = false) {
  document.documentElement.classList.toggle('dark', dark)
  $('#theme').setAttribute('aria-pressed', dark)
  const slug = current.slug
  if (!frame.src || failed) {
    failed = false
    $('#loading').hidden = false
    $('#loading').textContent = 'GPUI を読み込み中…'
    frame.src =
      'frame.html?load=' +
      Date.now() +
      '#' +
      slug +
      '/' +
      (dark ? 'dark' : 'light')
  } else {
    frame.contentWindow.postMessage({ slug, dark, reset }, location.origin)
  }
}
function select() {
  current =
    pages.find((p) => p.slug === location.hash.slice(1)) ||
    pages.find((p) => p.slug === 'pill-navigation')
  document.title = current.name + ' · EGPUI'
  $('#num').textContent =
    String(pages.indexOf(current) + 1).padStart(3, '0') + ' / ' + pages.length
  $('h1').textContent = current.name
  $('#original').href = 'https://easyui.site/components/' + current.slug
  $('code').textContent = ''
  list()
  $('nav [aria-current]')?.scrollIntoView({ block: 'nearest' })
  window.scrollTo(0, 0)
  mode(false)
  render(true)
}
window.addEventListener('message', ({ source, origin, data }) => {
  if (source !== frame.contentWindow || origin !== location.origin) return
  if (data.ready) {
    render(true)
    return
  }
  if (data.error) {
    failed = true
    $('#loading').hidden = false
    $('#loading').textContent = '描画できませんでした。↺ で再試行できます。'
  } else if (data.shown === current.slug) {
    $('#loading').hidden = true
    frame.dataset.shown = data.shown
  }
})
$('#drawer').onclick = () => drawer(!document.body.classList.contains('open'))
$('#veil').onclick = () => drawer(false)
$('#theme').onclick = () => {
  dark = !dark
  localStorage.setItem('egpui.theme', dark ? 'dark' : 'light')
  render()
}
$('#search').oninput = list
$('#star').onclick = () => {
  if (!favorites.delete(current.slug)) favorites.add(current.slug)
  localStorage.setItem('egpui.favorites', JSON.stringify([...favorites]))
  list()
}
$('#all').onclick = () => {
  saved = false
  list()
}
$('#saved').onclick = () => {
  saved = true
  list()
}
$('#expand').onclick = () => wide(!document.body.classList.contains('wide'))
$('#reset').onclick = () => render(true)
$('#demo').onclick = () => mode(false)
$('#code').onclick = async () => {
  const page = current
  mode(true)
  if ($('code').textContent) return
  try {
    const res = await fetch('examples/' + page.slug + '.rs')
    if (!res.ok) throw Error()
    const text = await res.text()
    if (page === current) $('code').textContent = text
  } catch {
    if (page === current) $('code').textContent = '使用例を取得できませんでした'
  }
}
$('#copy').onclick = async () => {
  try {
    await navigator.clipboard.writeText($('code').textContent)
    $('#copy').textContent = 'コピー済み'
  } catch {
    $('#copy').textContent = '手動でコピーしてください'
  }
  setTimeout(() => ($('#copy').textContent = 'コピー'), 1600)
}
window.onhashchange = select
window.onkeydown = (e) => {
  if (e.key === 'Escape') {
    drawer(false)
    wide(false)
  }
  if (e.key === '/' && document.activeElement !== $('#search')) {
    e.preventDefault()
    if (matchMedia('(max-width:800px)').matches) drawer(true)
    $('#search').focus()
  }
}
select()
