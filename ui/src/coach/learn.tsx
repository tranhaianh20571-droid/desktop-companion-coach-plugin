// 学习：用用户真实的协作片段出题，让他重新写一遍那条提示。
// 题目来自后端抽样的场景（此前的对话、AI 的回复、用户当时的提示、实际结果）。
import { useEffect, useState } from 'react'
import {
  AiOfflineHint, AiStatus, Icon, Meter, PreviewDialog, SectionHead, bySeverity, dateTime, list, obj, str, useAi,
} from './shared'
import type { TabProps } from './tabs'
import type { AiResult, QuizCount, QuizMode } from './types'

type Difficulty = 'easy' | 'medium' | 'hard'

interface QuizQuestion {
  type: 'choice' | 'blank'
  scene: number
  sceneTitle: string
  background: string
  question: string
  choices: string[]
  answer: number
  explanation: string
  ask: string
  points: string[]
}

interface GradeResult { score: number; hit: string[]; missed: string[]; better: string; comment: string }

interface QuizRecord { at: number; mode: QuizMode; count: number; correct: number; graded: number | null }

const QUIZ_KEY = 'coach.quiz.history'
const readHistory = (): QuizRecord[] => {
  try { return (JSON.parse(localStorage.getItem(QUIZ_KEY) ?? '[]') as QuizRecord[]).slice(0, 20) } catch { return [] }
}

const MODE_LABEL: Record<QuizMode, string> = { choice: '选择题', blank: '填空题', mixed: '混合' }
const COUNTS: QuizCount[] = [3, 5, 10]
const DIFFICULTY_LABEL: Record<Difficulty, string> = { easy: '入门', medium: '中等', hard: '进阶' }

const parseQuestions = (result: AiResult): QuizQuestion[] => list(result.data.questions).map(obj).map((q) => ({
  type: str(q.type) === 'blank' ? 'blank' : 'choice',
  scene: Number(q.scene) || 0,
  sceneTitle: str(q.sceneTitle),
  background: str(q.background),
  question: str(q.question),
  choices: list(q.choices).map(str),
  answer: Number(q.answer),
  explanation: str(q.explanation),
  ask: str(q.ask),
  points: list(q.points).map(str).filter(Boolean),
}))

const parseGrades = (result: AiResult): GradeResult[] => list(result.data.results).map(obj).map((g) => ({
  score: Math.min(100, Math.max(0, Number(g.score) || 0)),
  hit: list(g.hit).map(str).filter(Boolean),
  missed: list(g.missed).map(str).filter(Boolean),
  better: str(g.better),
  comment: str(g.comment),
}))

export function LearnTab({ data, days, project, aiReady, onConfigure }: TabProps) {
  const quiz = useAi()
  const grade = useAi()
  const [mode, setMode] = useState<QuizMode>('mixed')
  const [count, setCount] = useState<QuizCount>(5)
  const [difficulty, setDifficulty] = useState<Difficulty>('medium')
  const [picks, setPicks] = useState<Record<number, number>>({})
  const [drafts, setDrafts] = useState<Record<number, string>>({})
  const [grades, setGrades] = useState<GradeResult[]>([])
  const [history, setHistory] = useState<QuizRecord[]>(readHistory)
  const [recorded, setRecorded] = useState(false)

  const questions = quiz.flow.stage === 'done' ? parseQuestions(quiz.flow.result) : []
  const blanks = questions.map((q, i) => q.type === 'blank' ? i : -1).filter((i) => i >= 0)
  const choices = questions.map((q, i) => q.type === 'choice' ? i : -1).filter((i) => i >= 0)
  const allBlanksFilled = blanks.length > 0 && blanks.every((i) => (drafts[i] ?? '').trim())
  const canGrade = grade.flow.stage === 'idle' && allBlanksFilled && grades.length === 0
  const grading = grade.flow.stage === 'preparing' || grade.flow.stage === 'preview' || grade.flow.stage === 'sending'

  // Graded results arrive through the grade flow; mirror them into state rather than setting it during render.
  useEffect(() => {
    if (grade.flow.stage === 'done') setGrades(parseGrades(grade.flow.result))
  }, [grade.flow])

  // Record a finished round once. Choice answers count immediately; blank scores come from grading.
  useEffect(() => {
    if (!questions.length || recorded) return
    const hasBlanks = blanks.length > 0
    if (hasBlanks && grades.length !== blanks.length) return
    const correct = choices.filter((i) => picks[i] === questions[i].answer).length
    const graded = hasBlanks && grades.length
      ? Math.round(grades.reduce((sum, g) => sum + g.score, 0) / grades.length)
      : null
    const next = [{ at: Date.now(), mode, count, correct, graded }, ...history].slice(0, 20)
    try { localStorage.setItem(QUIZ_KEY, JSON.stringify(next)) } catch { /* history is optional */ }
    setHistory(next)
    setRecorded(true)
  }, [questions, picks, grades, blanks.length, choices.length, recorded, mode, count, history])

  const begin = () => {
    setPicks({}); setDrafts({}); setGrades([]); setRecorded(false)
    grade.cancel()
    void quiz.start({ kind: 'quiz', days, project, difficulty, mode, count })
  }
  const submit = () => {
    if (!canGrade) return
    void grade.start({
      kind: 'grade',
      questions: blanks.map((i) => ({
        scene: `${questions[i].sceneTitle}。${questions[i].background}`,
        ask: questions[i].ask,
        answer: drafts[i],
      })),
    })
  }

  const retry = () => { grade.cancel(); setGrades([]) }

  const focus = bySeverity(data.findings.filter((finding) => finding.status === 'triggered'))[0]
  const sample = data.scenarios.find((s) => s.reply) ?? data.scenarios[0]

  return <div className="coach-pad">
    {focus && <section className="coach-sec">
      <SectionHead title="本期最该改的一条" aside={focus.title} />
      <div className="coach-lesson">
        <div>
          <div className="lh">本期触发</div>
          <p>{focus.metric}</p>
        </div>
        <div>
          <div className="lh">可以这样改</div>
          <p>{focus.fix}</p>
          {focus.example && <pre className="coach-tpl-body">{focus.example}</pre>}
        </div>
      </div>
    </section>}

    {sample && <section className="coach-sec">
      <SectionHead title="从你的真实片段里出题" aside={`本时段有 ${data.scenarios.length} 个可用的片段`} />
      <p className="coach-muted coach-learn-note">
        每道题来自一段你真实的对话：当时的背景、AI 的回复、你写的那条提示。练习就是把那条提示重新写一遍。
        题目发出前可以先勾掉不想发给模型的片段。
      </p>
      <details className="coach-fold coach-learn-sample">
        <summary><Icon name="chev" />看看一个片段长什么样</summary>
        <div className="coach-fold-body">
          <p><b>{sample.project}</b> · 第 {sample.turn} 轮 · {sample.outcome}</p>
          {sample.before && <p><span className="coach-learn-k">你之前说</span>{sample.before}</p>}
          {sample.reply && <p><span className="coach-learn-k">AI 回复</span>{sample.reply}</p>}
          <p><span className="coach-learn-k">你这条</span>{sample.prompt}</p>
        </div>
      </details>
    </section>}

    <section className="coach-sec">
      <SectionHead title="练习" aside={`${MODE_LABEL[mode]} · ${count} 道 · ${DIFFICULTY_LABEL[difficulty]}`}>
        <button type="button" className="coach-btn coach-btn--solid" disabled={!aiReady || !data.scenarios.length}
          title={!aiReady ? '先在模型设置里配置模型' : !data.scenarios.length ? '这个范围没有可用的片段' : undefined}
          onClick={begin}>
          <Icon name="spark" />出题
        </button>
      </SectionHead>

      <div className="coach-learn-setup">
        <div className="coach-learn-field">
          <span className="coach-learn-label">题型</span>
          <div className="coach-seg coach-seg--light" role="group" aria-label="题型">
            {(['choice', 'blank', 'mixed'] as const).map((m) => <button key={m} type="button" aria-pressed={mode === m} onClick={() => setMode(m)}>{MODE_LABEL[m]}</button>)}
          </div>
        </div>
        <div className="coach-learn-field">
          <span className="coach-learn-label">题量</span>
          <div className="coach-seg coach-seg--light" role="group" aria-label="题量">
            {COUNTS.map((n) => <button key={n} type="button" aria-pressed={count === n} onClick={() => setCount(n)}>{n} 道</button>)}
          </div>
        </div>
        <div className="coach-learn-field">
          <span className="coach-learn-label">难度</span>
          <div className="coach-seg coach-seg--light" role="group" aria-label="难度">
            {(['easy', 'medium', 'hard'] as const).map((level) => <button key={level} type="button" aria-pressed={difficulty === level} onClick={() => setDifficulty(level)}>{DIFFICULTY_LABEL[level]}</button>)}
          </div>
        </div>
      </div>

      <AiStatus ai={quiz} idle={!aiReady
        ? <AiOfflineHint onConfigure={onConfigure} />
        : <p className="coach-muted">选好题型和题量后点「出题」。填空题全部写完后点「提交批改」，由模型按要点打分。</p>}>
        {() => {
          if (!questions.length) return <p className="coach-state" role="status">模型没有返回题目，请重试。</p>
          return <>
            <ol className="coach-quiz">
              {questions.map((q, index) => {
                if (q.type === 'blank') {
                  const g = grades[blanks.indexOf(index)]
                  const value = drafts[index] ?? ''
                  return <li key={index} className="coach-quiz-blank">
                    <div className="coach-quiz-scene">{q.sceneTitle || `片段 ${q.scene}`}</div>
                    <p>{q.background}</p>
                    <p className="coach-quiz-ask"><b>你来写：</b>{q.ask}</p>
                    <textarea rows={5} placeholder="像给 AI 发消息一样写下这条提示……" value={value} maxLength={2000}
                      aria-label={`第 ${index + 1} 题填空`}
                      disabled={grading || grades.length > 0}
                      onChange={(event) => setDrafts((current) => ({ ...current, [index]: event.target.value }))} />
                    {g
                      ? <div className="coach-ql-grade" role="status">
                        <div className="coach-ql-score"><b className="num">{g.score}</b><span>/ 100</span><span className="coach-muted">{g.comment}</span></div>
                        {g.hit.length > 0 && <p><span className="coach-learn-k coach-learn-k--ok">命中</span>{g.hit.join('；')}</p>}
                        {g.missed.length > 0 && <p><span className="coach-learn-k coach-learn-k--miss">遗漏</span>{g.missed.join('；')}</p>}
                        {g.better && <pre className="coach-tpl-body">{g.better}</pre>}
                      </div>
                      : q.points.length > 0 && <p className="coach-muted coach-quiz-points">参考要点 {q.points.length} 条，提交后对照。</p>}
                  </li>
                }
                const picked = picks[index]
                return <li key={index}>
                  <div className="coach-quiz-scene">{q.sceneTitle || `片段 ${q.scene}`}</div>
                  <p>{q.background}</p>
                  <p className="coach-quiz-ask"><b>{q.question}</b></p>
                  <div role="radiogroup" aria-label={`第 ${index + 1} 题`}>
                    {q.choices.map((choice, choiceIndex) => <button
                      key={choiceIndex}
                      type="button"
                      role="radio"
                      aria-checked={picked === choiceIndex}
                      disabled={picked !== undefined}
                      className={picked === undefined ? '' : choiceIndex === q.answer ? 'is-right' : picked === choiceIndex ? 'is-wrong' : ''}
                      onClick={() => setPicks((current) => ({ ...current, [index]: choiceIndex }))}
                    ><span className="k">{String.fromCharCode(65 + choiceIndex)}</span><span>{choice}</span></button>)}
                  </div>
                  {picked !== undefined && <p className="coach-qfb"><b>{picked === q.answer ? '答对了。' : `正确答案是 ${String.fromCharCode(65 + q.answer)}。`}</b>{q.explanation}</p>}
                </li>
              })}
            </ol>
            {blanks.length > 0 && grades.length !== blanks.length && <div className="coach-learn-submit">
              {grading && <p className="coach-muted coach-learn-hint">正在提交 {blanks.length} 条答案；发出前可以先勾掉不想发的题。</p>}
              {grade.flow.stage === 'idle' && <button type="button" className="coach-btn coach-btn--solid" disabled={!canGrade} onClick={submit}
                title={allBlanksFilled ? undefined : '先写完所有填空题'}>
                提交批改
              </button>}
            </div>}
          </>
        }}
      </AiStatus>
    </section>

    {history.length > 0 && <section className="coach-sec">
      <SectionHead title="最近成绩" />
      <div className="coach-history">
        {history.slice(0, 8).map((record) => <div className="coach-history-row" key={record.at}>
          <span>{dateTime.format(record.at)}</span>
          <span>{MODE_LABEL[record.mode]} · {record.count} 道</span>
          <Meter value={record.graded ?? record.correct} max={record.graded !== null ? 100 : record.count} label={recordLabel(record)} />
          <span className="num">{recordLabel(record)}</span>
        </div>)}
      </div>
    </section>}
    <PreviewDialog ai={quiz} />
    <PreviewDialog ai={grade} />
  </div>
}

const recordLabel = (record: QuizRecord) => record.graded !== null
  ? `${record.graded} 分`
  : `${record.correct}/${record.count}`
