import { useEffect, useRef, useState } from 'react'
import { isTauri } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { Lightbulb, Search } from 'lucide-react'
import { helpTopics } from './helpTopics'
import { FullscreenControls } from './FullscreenControls'
import { t } from './locale'
import { decorate, loadPreferences } from './preferences'
import { SearchBox } from './ui'
import mark from './mark.svg'
import './help.css'

export function Help() {
  const [selection, select] = useState(location.hash === '#help/activation' ? 'activation' : 'start')
  const [query, search] = useState('')
  const sidebar = useRef<HTMLElement>(null)
  const [language, setLanguage] = useState(document.documentElement.lang)
  useEffect(() => {
    const media = window.matchMedia('(prefers-color-scheme: dark)')
    function sync() {
      decorate(loadPreferences(), media.matches)
      setLanguage(document.documentElement.lang)
    }
    function find(e: KeyboardEvent) {
      if (e.metaKey && e.key.toLowerCase() === 'f') {
        e.preventDefault()
        sidebar.current?.querySelector('input')?.select()
      }
    }
    window.addEventListener('keydown', find)
    window.addEventListener('storage', sync)
    media.addEventListener('change', sync)
    return () => {
      window.removeEventListener('keydown', find)
      window.removeEventListener('storage', sync)
      media.removeEventListener('change', sync)
    }
  }, [])

  useEffect(() => {
    document.title = t('Code Launcher 使用指南', 'Code Launcher User Guide')
    if (isTauri()) void getCurrentWindow().setTitle(document.title)
  }, [language])

  const term = query.trim().toLowerCase()
  const topics = helpTopics().filter((topic) =>
    [topic.label, topic.title, topic.tip, ...topic.steps.flat()].join(' ').toLowerCase().includes(term),
  )
  const topic = topics.find((item) => item.id === selection) ?? topics[0]
  return (
    <div className="guide">
      <FullscreenControls />
      <nav className="guide-sidebar" ref={sidebar} aria-label={t('帮助主题', 'Help topics')}>
        <div className="row guide-brand">
          <img src={mark} alt="" width={30} height={30} />
          Code Launcher
        </div>
        <SearchBox query={query} set={search} placeholder={t('搜索帮助', 'Search help')} />
        {topics.map(({ label, icon: Icon, id }) => (
          <button key={id} aria-current={topic.id === id ? 'page' : undefined} onClick={() => select(id)}>
            <Icon size={16} />
            {label}
          </button>
        ))}
      </nav>
      {topic ? (
        <article className="guide-article" key={topic.id} tabIndex={0} aria-labelledby="topic-title">
          <h1 id="topic-title">{topic.title}</h1>
          {topic.id === 'keys' ? (
            topic.steps.map(([action, key]) => (
              <div className="guide-key row" key={key}>
                {action}
                <kbd>{key}</kbd>
              </div>
            ))
          ) : (
            <ol>
              {topic.steps.map(([heading, detail, example]) => (
                <li key={heading}>
                  <h2>{heading}</h2>
                  <p>{detail}</p>
                  {example && (
                    <pre>
                      <code>{example}</code>
                    </pre>
                  )}
                </li>
              ))}
            </ol>
          )}
          {topic.tip && (
            <div className="guide-tip">
              <Lightbulb size={16} />
              {topic.tip}
            </div>
          )}
        </article>
      ) : (
        <div className="center-message" role="status">
          <Search size={24} />
          {t('没有匹配的帮助主题', 'No matching help topics')}
          <button className="link" onClick={() => search('')}>
            {t('显示全部主题', 'Show all topics')}
          </button>
        </div>
      )}
    </div>
  )
}
