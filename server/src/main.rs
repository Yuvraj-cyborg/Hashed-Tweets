use actix_web::{get, post, web, App, HttpResponse, HttpServer, Responder};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use std::path::Path;
use std::fs;
use sha2::{Digest, Sha256};
use solana_sdk::{
    pubkey::Pubkey,
    signature::{Keypair, Signer},
    transaction::Transaction,
    instruction::{AccountMeta, Instruction},
};
use solana_client::rpc_client::RpcClient;
use std::str::FromStr;

const PROGRAM_ID: &str = "5K48SvpPmUMikA8n2cNkr7CKK8NVVh4uCyrzSp1UAHmd";
const RPC_URL: &str = "https://api.devnet.solana.com"; 

const HTML_UI: &str = r#"
<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>Origin Protocol - No Wallet Required</title>
    <style>
        :root { --bg: #0f172a; --card: #1e293b; --text: #e2e8f0; --accent: #ab9aff; }
        body { background: var(--bg); color: var(--text); font-family: monospace; max-width: 800px; margin: 0 auto; padding: 20px; overflow: hidden; }
        .container { display: grid; gap: 20px; }
        .card { background: var(--card); padding: 20px; border-radius: 8px; border: 1px solid #334155; }
        textarea { width: 100%; height: 120px; background: #0f172a; color: white; border: 1px solid #475569; padding: 10px; margin-bottom: 10px; border-radius: 4px; }
        button { background: var(--accent); color: #1e1e2e; border: none; padding: 12px 24px; cursor: pointer; font-weight: bold; border-radius: 4px; width: 100%; }
        button:disabled { opacity: 0.5; cursor: not-allowed; }
        .log { background: black; color: #4ade80; padding: 10px; height: 150px; overflow: hidden; font-size: 12px; border: 1px solid #334155; border-radius: 4px; }
        .badge { display: inline-block; background: #10b981; color: white; padding: 4px 8px; border-radius: 4px; font-size: 11px; margin-left: 10px; }
    </style>
</head>
<body>
    <div style="margin-bottom: 20px;">
        <h1>Origin Protocol <span class="badge">NO WALLET NEEDED</span></h1>
        <p style="opacity: 0.7; margin-top: 5px;">Secure your content on Solana blockchain - Free & instant</p>
    </div>

    <div class="container">
        <div class="card">
            <h3>Register Content</h3>
            <textarea id="contentInput" placeholder="Enter your original text here...&#10;&#10;Your content will be verified for uniqueness and secured on the blockchain automatically."></textarea>
            <button id="submitBtn" onclick="submitContent()">Submit & Verify</button>
        </div>

        <div class="card">
            <h3>Activity Log</h3>
            <div id="logs" class="log">System Ready. No wallet required - server handles all blockchain interactions!</div>
        </div>
    </div>

    <script>
        function log(msg, type='info') {
            const el = document.getElementById('logs');
            const color = type === 'error' ? '#ef4444' : type === 'success' ? '#10b981' : '#4ade80';
            const time = new Date().toLocaleTimeString();
            el.innerHTML = `<div><span style="opacity:0.5">[${time}]</span> <span style="color:${color}">${msg}</span></div>` + el.innerHTML;
        }

        async function submitContent() {
            const content = document.getElementById('contentInput').value.trim();
            if(!content) return log("Please enter some content", 'error');

            const btn = document.getElementById('submitBtn');
            btn.disabled = true;
            btn.innerText = 'Processing...';

            try {
                log("Checking content uniqueness...");
                
                const res = await fetch('/submit_content', {
                    method: 'POST',
                    headers: { 'Content-Type': 'application/json' },
                    body: JSON.stringify({ content })
                });

                const result = await res.json();

                if (result.status === 'blocked') {
                    log(`Content is ${result.similarity.toFixed(1)}% similar to existing records.`, 'error');
                } else if (result.status === 'success') {
                    log(`Content registered on blockchain!`, 'success');
                    log(`Transaction: ${result.signature}`, 'success');
                    log(`View on Solscan: https://solscan.io/tx/${result.signature}?cluster=devnet`);
                    document.getElementById('contentInput').value = '';
                } else {
                    log(`${result.message || 'Unknown error'}`, 'error');
                }

            } catch (err) {
                log("Error: " + err.message, 'error');
            } finally {
                btn.disabled = false;
                btn.innerText = 'Submit & Verify';
            }
        }

        // Allow Enter key to submit (Ctrl+Enter for new line)
        document.getElementById('contentInput').addEventListener('keydown', function(e) {
            if (e.key === 'Enter' && !e.ctrlKey && !e.shiftKey) {
                e.preventDefault();
                submitContent();
            }
        });
    </script>
</body>
</html>
"#;


#[derive(Serialize, Deserialize)]
struct ContentRequest {
    content: String,
}

#[derive(Serialize)]
struct SubmitResponse {
    status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    signature: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    similarity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
}

struct AppState {
    local_cache: Mutex<Vec<String>>,
    keypair: Keypair,
}

fn calculate_jaccard_similarity(s1: &str, s2: &str) -> f64 {
    let s1_lower = s1.to_lowercase();
    let s2_lower = s2.to_lowercase();
    
    let set1: Vec<&str> = s1_lower.split_whitespace().collect();
    let set2: Vec<&str> = s2_lower.split_whitespace().collect();
    let intersection = set1.iter().filter(|k| set2.contains(k)).count();
    let union = set1.len() + set2.len() - intersection;
    if union == 0 { return 0.0; }
    (intersection as f64 / union as f64) * 100.0
}

fn hash_content(content: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(content.as_bytes());
    format!("{:x}", hasher.finalize())
}

fn derive_pda(content_hash: &str, program_id: &Pubkey) -> (Pubkey, u8) {
    let hash_bytes = content_hash.as_bytes();
    let truncated = &hash_bytes[..hash_bytes.len().min(32)];
    
    Pubkey::find_program_address(
        &[b"post", truncated],
        program_id
    )
}

fn build_register_instruction(
    content_hash: &str,
    snippet: &str,
    pda: &Pubkey,
    payer: &Pubkey,
    program_id: &Pubkey,
) -> Instruction {
    // Anchor discriminator for "register_content"
    let discriminator: [u8; 8] = [170, 55, 41, 115, 252, 248, 38, 144];
    
    // Serialize arguments: content_hash (String) + snippet (String)
    let mut data = Vec::new();
    data.extend_from_slice(&discriminator);
    
    // Encode content_hash
    let hash_bytes = content_hash.as_bytes();
    data.extend_from_slice(&(hash_bytes.len() as u32).to_le_bytes());
    data.extend_from_slice(hash_bytes);
    
    // Encode snippet
    let snippet_bytes = snippet.as_bytes();
    data.extend_from_slice(&(snippet_bytes.len() as u32).to_le_bytes());
    data.extend_from_slice(snippet_bytes);
    
    let system_program_id = Pubkey::from_str("11111111111111111111111111111111").unwrap();
    
    Instruction {
        program_id: *program_id,
        accounts: vec![
            AccountMeta::new(*pda, false),
            AccountMeta::new(*payer, true),
            AccountMeta::new_readonly(system_program_id, false),
        ],
        data,
    }
}

#[get("/")]
async fn index() -> impl Responder {
    HttpResponse::Ok().content_type("text/html").body(HTML_UI)
}

#[post("/submit_content")]
async fn submit_content(
    data: web::Json<ContentRequest>,
    state: web::Data<AppState>,
) -> impl Responder {
    let cache = state.local_cache.lock().unwrap();
    let mut max_sim = 0.0;
    
    for doc in cache.iter() {
        let sim = calculate_jaccard_similarity(&data.content, doc);
        if sim > max_sim { max_sim = sim; }
    }
    drop(cache);

    if max_sim > 60.0 {
        return HttpResponse::Ok().json(SubmitResponse {
            status: "blocked".to_string(),
            signature: None,
            similarity: Some(max_sim),
            message: Some("Content too similar to existing records".to_string()),
        });
    }

    let content = data.content.clone();
    let content_hash = hash_content(&content);
    let snippet = content.chars().take(50).collect::<String>();
    
    let program_id = Pubkey::from_str(PROGRAM_ID).unwrap();
    let (pda, _bump) = derive_pda(&content_hash, &program_id);
    
    let instruction = build_register_instruction(
        &content_hash,
        &snippet,
        &pda,
        &state.keypair.pubkey(),
        &program_id,
    );
    
    let rpc_url = RPC_URL.to_string();
    let keypair_bytes = state.keypair.to_bytes();
    
    let result = web::block(move || {
        let client = RpcClient::new(rpc_url);
        let keypair = Keypair::try_from(keypair_bytes.as_ref()).unwrap();
        
        let recent_blockhash = client.get_latest_blockhash()?;
        
        let transaction = Transaction::new_signed_with_payer(
            &[instruction],
            Some(&keypair.pubkey()),
            &[&keypair],
            recent_blockhash,
        );
        
        client.send_and_confirm_transaction(&transaction)
    })
    .await;
    
    match result {
        Ok(Ok(signature)) => {
            let mut cache = state.local_cache.lock().unwrap();
            cache.push(content);
            
            HttpResponse::Ok().json(SubmitResponse {
                status: "success".to_string(),
                signature: Some(signature.to_string()),
                similarity: Some(max_sim),
                message: None,
            })
        }
        Ok(Err(e)) => {
            HttpResponse::Ok().json(SubmitResponse {
                status: "error".to_string(),
                signature: None,
                similarity: None,
                message: Some(format!("Transaction failed: {}", e)),
            })
        }
        Err(e) => {
            HttpResponse::Ok().json(SubmitResponse {
                status: "error".to_string(),
                signature: None,
                similarity: None,
                message: Some(format!("Blocking error: {}", e)),
            })
        }
    }
}

fn load_or_create_keypair() -> Keypair {
    let keypair_path = "server_keypair.json";
    
    if Path::new(keypair_path).exists() {
        let data = fs::read_to_string(keypair_path).expect("Failed to read keypair file");
        let bytes: Vec<u8> = serde_json::from_str(&data).expect("Failed to parse keypair");
        Keypair::try_from(bytes.as_slice()).expect("Failed to create keypair from bytes")
    } else {
        let keypair = Keypair::new();
        let bytes = keypair.to_bytes();
        let json = serde_json::to_string(&bytes.to_vec()).expect("Failed to serialize keypair");
        fs::write(keypair_path, json).expect("Failed to save keypair");
        println!("Created new keypair and saved to {}", keypair_path);
        keypair
    }
}

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    println!("Starting Origin Protocol Server...");
    println!("Server URL: http://127.0.0.1:8080");
    println!("No wallet required for users");
    
    let keypair = load_or_create_keypair();
    println!("Server Wallet: {}", keypair.pubkey());
    println!("WARNING: This wallet needs SOL on devnet to pay transaction fees");
    println!("Fund it at: https://faucet.solana.com");
    
    let app_state = web::Data::new(AppState {
        local_cache: Mutex::new(vec!["Initial genesis block content".to_string()]),
        keypair,
    });

    HttpServer::new(move || {
        App::new()
            .app_data(app_state.clone())
            .service(index)
            .service(submit_content)
    })
    .bind(("127.0.0.1", 8080))?
    .run()
    .await
}