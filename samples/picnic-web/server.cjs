const http = require('node:http')
const [mode, port] = process.argv.slice(2)
const isApi = mode === 'mock'
const snacks = ['海苔饭团', '草莓三明治', '黄油饼干', '一盒小番茄']
const page = `<!doctype html>
<html lang="zh-CN">
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>周末野餐 · Code Launcher</title>
  <style>
    body { max-width: 28rem; margin: 10vh auto; padding: 0 1.5rem; font: 16px/1.6 system-ui; color: #264634; background: #faf9f2 }
    label { display: block; padding: .6rem 0; border-bottom: 1px solid #dce4d8; cursor: pointer }
    input { margin-right: .75rem; accent-color: #347351 }
    input:checked + span { color: #647368; text-decoration: line-through }
    footer { margin-top: 2rem; font-size: .875rem }
  </style>
  <h1>周末野餐</h1>
  <p>零食装进背包后，勾一下清单。</p>
  ${snacks.map((snack) => `<label><input type="checkbox"><span>${snack}</span></label>`).join('\n  ')}
  <footer>在 Code Launcher 中可以查看请求日志或停止服务。</footer>
</html>`

const server = http.createServer((req, res) => {
  console.log(req.method, req.url)
  res.setHeader('Content-Type', isApi ? 'application/json' : 'text/html; charset=utf-8')
  res.end(isApi ? JSON.stringify({ status: 'ok', snacks }) : page)
})
console.log('Node.js', process.version)
console.log(isApi ? 'Starting snack-api…' : 'Starting picnic-web…')
server.listen(Number(port), '127.0.0.1', () => {
  console.log('Ready on http://127.0.0.1:' + port)
  console.log('Waiting for requests…')
})
process.on('SIGTERM', () => server.close())
