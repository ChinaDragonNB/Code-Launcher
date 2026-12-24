import './style.css'
import { createRoot } from 'react-dom/client'
import { App } from './App'
import { Help } from './Help'

import { loadPreferences, decorate } from './preferences'
decorate(loadPreferences(), window.matchMedia('(prefers-color-scheme: dark)').matches)
const guide = location.hash === '#help' || location.hash === '#help/activation'
createRoot(document.getElementById('root')!).render(guide ? <Help /> : <App />)
