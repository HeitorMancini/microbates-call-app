import { mount } from 'svelte';
import '../app.css';
import 'blobatar/motion.css';
import HomePreview from './HomePreview.svelte';

mount(HomePreview, { target: document.getElementById('app')! });
