// Copy this file to `firebase-config.js` (and place in your static root / dist)
// or inject `window.__API_BOT_FIREBASE_CONFIG` before loading the app.
// Never commit real secrets if your repository has restricted rules; note that
// Firebase Web API keys are public client identifiers protected by Firestore Security Rules.
window.__API_BOT_FIREBASE_CONFIG = {
  apiKey: "YOUR_FIREBASE_API_KEY",
  authDomain: "YOUR_PROJECT_ID.firebaseapp.com",
  projectId: "YOUR_PROJECT_ID",
  storageBucket: "YOUR_PROJECT_ID.firebasestorage.app",
  messagingSenderId: "YOUR_MESSAGING_SENDER_ID",
  appId: "YOUR_FIREBASE_APP_ID"
};
