//! FPS e frame time do jogo aberto (via MangoHud), com histórico para o gráfico do display.

use std::collections::VecDeque;

use open_turzx_core::SemFps;
use open_turzx_sensors::fps::{self, LeitorFps};
use open_turzx_sensors::jogos;

/// Quadros guardados (~8 s a 144 FPS).
const QUADROS: usize = 1200;
/// Janela do gráfico, em ms de jogo.
const JANELA_MS: f32 = 5000.0;
/// Colunas do gráfico; cada uma mostra o pior quadro do seu trecho.
const COLUNAS: usize = 90;
/// De quantas em quantas leituras procurar um jogo sem o MangoHud.
const PROCURA_A_CADA: u32 = 5;

pub struct MonitorFps {
    leitor: Option<LeitorFps>,
    demo: bool,
    passo: u32,
    jogo: Option<String>,
    frametimes: VecDeque<f32>,
    /// Jogo do Steam rodando sem o MangoHud.
    sem_mangohud: Option<String>,
}

impl MonitorFps {
    pub fn new(demo: bool) -> Self {
        // Logs de versões anteriores do app eram por intervalo; agora é por quadro.
        let _ = fps::atualizar_bloco();
        let mut m = Self { leitor: None, demo, passo: 0, jogo: None, frametimes: VecDeque::new(), sem_mangohud: None };
        m.recarregar();
        m
    }

    /// Relê a configuração do MangoHud (depois de ligar/desligar pela interface).
    pub fn recarregar(&mut self) {
        let i = fps::integracao();
        self.leitor = i.ativa.then(|| LeitorFps::new(i.pasta));
        if self.leitor.is_none() {
            self.jogo = None;
            self.frametimes.clear();
            self.sem_mangohud = None;
        }
    }

    pub fn ativo(&self) -> bool {
        self.demo || self.leitor.is_some()
    }

    /// Uma leitura por segundo.
    pub fn avancar(&mut self) {
        self.passo += 1;
        if self.leitor.is_some() && !self.demo && self.passo % PROCURA_A_CADA == 1 {
            self.sem_mangohud = jogos::jogo_sem_mangohud();
        }
        let novos = if self.demo {
            // ~144 FPS com um engasgo de vez em quando.
            let n = self.passo;
            let quadros = (0..144).map(|i| if (n * 144 + i) % 400 == 0 { 24.0 } else { 6.9 + 0.5 * ((i as f32) * 0.3 + n as f32).sin() });
            Some(("Cyberpunk2077".to_string(), quadros.collect::<Vec<f32>>()))
        } else {
            self.leitor.as_mut().and_then(|l| l.ler()).map(|q| (q.jogo, q.frametimes))
        };
        match novos {
            Some((jogo, quadros)) => {
                if self.jogo.as_deref() != Some(&jogo) {
                    self.frametimes.clear();
                }
                self.jogo = Some(jogo);
                self.frametimes.extend(quadros);
                while self.frametimes.len() > QUADROS {
                    self.frametimes.pop_front();
                }
            }
            // Jogo fechado: o próximo começa com o gráfico limpo.
            None => {
                self.jogo = None;
                self.frametimes.clear();
            }
        }
    }

    /// FPS do último segundo de quadros.
    pub fn fps(&self) -> Option<f32> {
        self.jogo.as_ref()?;
        let (mut tempo, mut quadros) = (0.0f32, 0u32);
        for ft in self.frametimes.iter().rev() {
            if tempo >= 1000.0 {
                break;
            }
            tempo += ft;
            quadros += 1;
        }
        (quadros > 0 && tempo > 0.0).then(|| quadros as f32 * 1000.0 / tempo)
    }

    /// Frame time dos últimos `JANELA_MS`, em colunas com o pior quadro de cada trecho,
    /// normalizado (0–1). A escala dá folga acima dos picos e nunca fica abaixo de 2× a
    /// mediana, para um jogo estável não parecer uma serra.
    pub fn serie(&self) -> Vec<f32> {
        let mut janela: Vec<f32> = Vec::new();
        let mut tempo = 0.0;
        for ft in self.frametimes.iter().rev() {
            if tempo >= JANELA_MS {
                break;
            }
            tempo += ft;
            janela.push(*ft);
        }
        if janela.len() < 2 {
            return Vec::new();
        }
        janela.reverse();
        let por_coluna = janela.len().div_ceil(COLUNAS);
        let colunas: Vec<f32> = janela.chunks(por_coluna).map(|c| c.iter().copied().fold(0.0, f32::max)).collect();
        let mut ordenado = janela.clone();
        ordenado.sort_by(f32::total_cmp);
        let mediana = ordenado[ordenado.len() / 2];
        let pico = colunas.iter().copied().fold(0.0f32, f32::max);
        let escala = (pico * 1.15).max(mediana * 2.0).max(8.0);
        colunas.iter().map(|v| v / escala).collect()
    }

    /// Jogo aberto sem o MangoHud, enquanto nenhum outro estiver informando o FPS.
    pub fn jogo_sem_mangohud(&self) -> Option<&str> {
        self.sem_mangohud.as_deref().filter(|_| self.jogo.is_none())
    }

    /// O aviso desse jogo no display.
    pub fn aviso_display(&self) -> Option<SemFps> {
        let jogo = self.jogo_sem_mangohud()?;
        let (instrucao, comando) = if jogos::mangohud_instalado() {
            ("No Steam, nas opções de inicialização do jogo:", jogos::COMANDO)
        } else {
            ("Instale o MangoHud no computador.", "")
        };
        Some(SemFps { titulo: format!("Sem FPS: {jogo}"), instrucao: instrucao.into(), comando: comando.into() })
    }

    pub fn status(&self) -> String {
        if let Some(jogo) = self.jogo_sem_mangohud() {
            return format!("{jogo} está aberto sem o MangoHud.");
        }
        match (&self.jogo, self.fps()) {
            (Some(jogo), Some(fps)) => format!("{jogo} · {fps:.0} FPS · {} ms", format!("{:.1}", 1000.0 / fps).replace('.', ",")),
            (Some(jogo), None) => format!("{jogo} · aguardando quadros"),
            _ if self.ativo() && !self.demo && !fps::mangohud_na_sessao() => {
                "Ligado. Saia e entre de novo na sessão para valer nos jogos Vulkan.".into()
            }
            _ if self.ativo() => "Aguardando um jogo…".into(),
            _ => String::new(),
        }
    }
}
